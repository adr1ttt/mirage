use lab::{Cell, Duel, Mode, Net};
use mirage::{Buttons, Predictor};
use wasm_bindgen::prelude::*;

use crate::view::{correction, write_view};

/// Short enough that a peer never runs two frames in one slice, so every
/// rollback is compared with the state at the same frame.
const SLICE_US: u64 = 8_000;
const SECOND_US: u64 = 1_000_000;

/// Two matches fed the same buttons over the same network settings. Side 0
/// waits for the other player's input, side 1 guesses it and rolls back.
#[wasm_bindgen]
pub struct Demo {
    sides: [Side; 2],
}

struct Side {
    duel: Duel,
    correction: [f32; 6],
    traffic: Traffic,
}

/// Bytes sent over the last full second.
#[derive(Default)]
struct Traffic {
    elapsed_us: u64,
    sent_before: u64,
    per_second: u64,
}

impl Side {
    fn new(mode: Mode, predictor: Predictor, seed: u64) -> Self {
        Side {
            duel: Duel::new(mode, predictor, net(0.0, 0.0, 0.0, 0.0), seed),
            correction: [0.0; 6],
            traffic: Traffic::default(),
        }
    }

    fn advance(&mut self, dt_us: u64, input: Option<Buttons>) {
        self.duel.advance(dt_us, input);
        if let Some(rollback) = self.duel.take_rollback() {
            let moved = correction(&rollback.before, self.duel.peer(0).state());
            for (sum, d) in self.correction.iter_mut().zip(moved) {
                *sum += d;
            }
        }
        let sent = self.duel.peer(0).stats().bytes_out;
        self.traffic.record(dt_us, sent);
    }
}

impl Traffic {
    fn record(&mut self, dt_us: u64, sent: u64) {
        self.elapsed_us += dt_us;
        if self.elapsed_us >= SECOND_US {
            self.per_second = (sent - self.sent_before) * SECOND_US / self.elapsed_us;
            self.sent_before = sent;
            self.elapsed_us = 0;
        }
    }
}

#[wasm_bindgen]
impl Demo {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: u32) -> Demo {
        let seed = u64::from(seed);
        Demo {
            sides: [
                Side::new(Mode::Lockstep, Predictor::RepeatLast, seed),
                Side::new(Mode::Rollback, Predictor::RepeatLast, seed),
            ],
        }
    }

    /// Ping and jitter in milliseconds, loss and burst from 0 to 1.
    pub fn set_net(&mut self, ping: f64, jitter: f64, loss: f64, burst: f64) {
        for side in &mut self.sides {
            side.duel.set_net(net(ping, jitter, loss, burst));
        }
    }

    /// Moves both matches forward. A negative input hands player 0 to a bot.
    pub fn advance(&mut self, dt_us: u32, input: i32) {
        let input = Buttons::try_from(input).ok();
        let mut left = u64::from(dt_us);
        while left > 0 {
            let slice = left.min(SLICE_US);
            for side in &mut self.sides {
                side.advance(slice, input);
            }
            left -= slice;
        }
    }

    pub fn view(&self, side: usize) -> Vec<f32> {
        write_view(self.sides[side].duel.peer(0).state())
    }

    /// The same moment on the opponent's machine.
    pub fn truth(&self, side: usize) -> Vec<f32> {
        write_view(self.sides[side].duel.peer(1).state())
    }

    /// Total jump caused by rollbacks since the last call.
    pub fn correction(&mut self, side: usize) -> Vec<f32> {
        std::mem::take(&mut self.sides[side].correction).to_vec()
    }

    pub fn strip(&self, side: usize) -> Vec<i16> {
        let cells = self.sides[side].duel.strip().iter();
        cells
            .map(|cell| match cell {
                Cell::Stall => -1,
                Cell::Clean => 0,
                Cell::Rollback(depth) => i16::from(*depth),
            })
            .collect()
    }

    pub fn stats(&self, side: usize) -> Vec<f32> {
        let Side { duel, traffic, .. } = &self.sides[side];
        let peer = duel.peer(0);
        let s = peer.stats();
        vec![
            duel.input_lag_ms(),
            duel.fps(),
            s.rollbacks as f32,
            s.resimulated as f32,
            s.max_depth as f32,
            s.stalls as f32,
            s.predicted as f32,
            s.mispredicted as f32,
            s.rtt_ms,
            traffic.per_second as f32,
            peer.desync().map_or(-1.0, |frame| frame as f32),
            s.checks as f32,
        ]
    }
}

fn net(ping_ms: f64, jitter_ms: f64, loss: f64, burst: f64) -> Net {
    Net {
        ping_ms,
        jitter_ms,
        loss,
        burst,
    }
}
