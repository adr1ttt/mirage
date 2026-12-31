//! One side of a real two-player match. JavaScript owns the connection and the
//! clock; this owns the session and decides when a frame is due.

use std::collections::VecDeque;

use lab::{Link, Net};
use mirage::{Buttons, Config, Session, Tick, FRAME_US};
use puck::Puck;
use wasm_bindgen::prelude::*;

use crate::view::{correction, write_view};

const STRIP_LEN: usize = 120;
const SECOND_US: u64 = 1_000_000;

/// A tab that was in the background for a minute should not replay the minute.
/// The other player cannot have run ahead further than the prediction limit anyway.
const MAX_CATCH_UP_US: u64 = 250_000;

const STALL: i16 = -1;
const CLEAN: i16 = 0;

const NO_LAG: Net = Net {
    ping_ms: 0.0,
    jitter_ms: 0.0,
    loss: 0.0,
    burst: 0.0,
};

struct Match {
    session: Session<Puck>,
    /// Holds outgoing packets back to fake a worse connection. A no-op by default.
    outbox: Link,
    /// When the next step is due on the page's clock. Unset until the first call.
    due_us: Option<u64>,
    /// Since when the buttons for the next frame have been waiting to be taken.
    waiting_since: Option<u64>,
    /// Sample times of inputs accepted but not yet used by a frame.
    accepted: VecDeque<u64>,
    /// Frames advanced over the last second: when, and how old their input was.
    recent: VecDeque<(u64, u64)>,
    /// Packets built over the last second: when, and how big.
    sent: VecDeque<(u64, usize)>,
    strip: VecDeque<i16>,
    /// Jump caused by rollbacks since the page last asked.
    correction: [f32; 6],
}

impl Match {
    fn new(local: usize) -> Match {
        Match {
            session: Session::new(Puck::new(), local, Config::rollback()),
            outbox: Link::new(NO_LAG, local as u64 + 1),
            due_us: None,
            waiting_since: None,
            accepted: VecDeque::new(),
            recent: VecDeque::new(),
            sent: VecDeque::new(),
            strip: VecDeque::from([CLEAN; STRIP_LEN]),
            correction: [0.0; 6],
        }
    }

    fn advance(&mut self, now_us: u64, input: Buttons) {
        let oldest = now_us.saturating_sub(MAX_CATCH_UP_US);
        let mut due = self.due_us.unwrap_or(now_us).max(oldest);
        while due <= now_us {
            self.step(now_us, input);
            due += (FRAME_US as f64 / self.session.pace()).round() as u64;
        }
        self.due_us = Some(due);
    }

    fn step(&mut self, now_us: u64, input: Buttons) {
        let since = *self.waiting_since.get_or_insert(now_us);
        let cell = match self.session.tick(input, now_us) {
            Tick::Waiting => CLEAN,
            Tick::Stalled => STALL,
            Tick::Advanced { rollback } => {
                self.note_frame(since, now_us);
                rollback.map_or(CLEAN, |r| {
                    let moved = correction(&r.before, self.session.state());
                    for (sum, d) in self.correction.iter_mut().zip(moved) {
                        *sum += d;
                    }
                    r.depth as i16
                })
            }
        };
        self.strip.pop_front();
        self.strip.push_back(cell);

        let packet = self.session.packet(now_us);
        self.sent.push_back((now_us, packet.len()));
        self.outbox.send(now_us, packet);

        self.recent.retain(|(at, _)| at + SECOND_US > now_us);
        self.sent.retain(|(at, _)| at + SECOND_US > now_us);
    }

    /// The session holds each input for `input_delay` frames, so the one used
    /// now was accepted that many frames ago.
    fn note_frame(&mut self, since: u64, now_us: u64) {
        self.waiting_since = None;
        self.accepted.push_back(since);
        if self.accepted.len() > self.session.input_delay() as usize {
            let sampled = self.accepted.pop_front().unwrap_or(now_us);
            self.recent.push_back((now_us, now_us - sampled));
        }
    }

    fn receive(&mut self, packet: &[u8], now_us: u64) {
        self.session.receive(packet, now_us);
    }

    fn outgoing(&mut self, now_us: u64) -> Option<Vec<u8>> {
        self.outbox.recv(now_us)
    }

    fn input_lag_ms(&self) -> f32 {
        let total: u64 = self.recent.iter().map(|(_, age)| age).sum();
        total as f32 / self.recent.len().max(1) as f32 / 1000.0
    }

    fn stats(&self) -> Vec<f32> {
        let s = self.session.stats();
        let bytes: usize = self.sent.iter().map(|(_, len)| len).sum();
        vec![
            self.input_lag_ms(),
            self.recent.len() as f32,
            s.rollbacks as f32,
            s.resimulated as f32,
            s.max_depth as f32,
            s.stalls as f32,
            s.predicted as f32,
            s.mispredicted as f32,
            s.rtt_ms,
            bytes as f32,
            self.session.desync().map_or(-1.0, |frame| frame as f32),
            s.checks as f32,
        ]
    }
}

/// Feed it packets and button states, send whatever `outgoing` returns.
/// Times are microseconds on any clock that never runs backwards.
#[wasm_bindgen]
pub struct Online(Match);

#[wasm_bindgen]
impl Online {
    #[wasm_bindgen(constructor)]
    pub fn new(local: usize) -> Online {
        Online(Match::new(local.min(1)))
    }

    /// Fake lag on top of the real connection, for packets leaving this side.
    pub fn set_net(&mut self, ping: f64, jitter: f64, loss: f64, burst: f64) {
        self.0.outbox.set(Net {
            ping_ms: ping,
            jitter_ms: jitter,
            loss,
            burst,
        });
    }

    pub fn advance(&mut self, now_us: f64, input: u16) {
        self.0.advance(now_us as u64, input);
    }

    pub fn receive(&mut self, bytes: &[u8], now_us: f64) {
        self.0.receive(bytes, now_us as u64);
    }

    /// The next packet due to leave. Call until it returns `undefined`.
    pub fn outgoing(&mut self, now_us: f64) -> Option<Vec<u8>> {
        self.0.outgoing(now_us as u64)
    }

    pub fn running(&self) -> bool {
        self.0.session.is_running()
    }

    pub fn view(&self) -> Vec<f32> {
        write_view(self.0.session.state())
    }

    /// Total jump caused by rollbacks since the last call.
    pub fn correction(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.0.correction).to_vec()
    }

    pub fn strip(&self) -> Vec<i16> {
        self.0.strip.iter().copied().collect()
    }

    pub fn stats(&self) -> Vec<f32> {
        self.0.stats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use puck::Bot;

    /// Two matches joined by a perfect wire, so any lag comes from their own outboxes.
    struct Pair {
        sides: [Match; 2],
        bots: [Bot; 2],
        now_us: u64,
    }

    impl Pair {
        fn new() -> Pair {
            Pair {
                sides: [Match::new(0), Match::new(1)],
                bots: [Bot::new(5, 0), Bot::new(6, 1)],
                now_us: 1_000_000,
            }
        }

        fn add_lag(&mut self, net: Net) {
            for side in &mut self.sides {
                side.outbox.set(net);
            }
        }

        /// One 60 Hz display refresh, during which only `awake` sides get to run.
        fn refresh(&mut self, awake: [bool; 2]) {
            self.now_us += FRAME_US;
            for i in 0..2 {
                if awake[i] {
                    let input = self.bots[i].think(self.sides[i].session.state());
                    self.sides[i].advance(self.now_us, input);
                }
                while let Some(packet) = self.sides[i].outgoing(self.now_us) {
                    self.sides[1 - i].receive(&packet, self.now_us);
                }
            }
        }

        fn run(&mut self, refreshes: u32, awake: [bool; 2]) {
            for _ in 0..refreshes {
                self.refresh(awake);
            }
        }

        fn frames(&self) -> [u32; 2] {
            [0, 1].map(|i| self.sides[i].session.frame())
        }
    }

    const BAD: Net = Net {
        ping_ms: 120.0,
        jitter_ms: 15.0,
        loss: 0.05,
        burst: 0.3,
    };

    #[test]
    fn a_match_with_fake_lag_keeps_pace_and_agrees() {
        let mut pair = Pair::new();
        pair.add_lag(BAD);
        pair.run(3600, [true; 2]);

        for (side, frame) in pair.sides.iter().zip(pair.frames()) {
            assert!(side.session.is_running());
            assert!(frame > 3400, "only {frame} frames in a minute");
            assert_eq!(side.session.desync(), None);
            let stats = side.stats();
            assert!(stats[2] > 0.0, "a laggy match has to roll back");
            assert!(
                (120.0..220.0).contains(&stats[8]),
                "ping reads {} ms",
                stats[8]
            );
            assert!(stats[11] > 0.0, "no checksums were compared");
        }
    }

    #[test]
    fn a_sleeping_tab_pauses_the_match_and_it_recovers() {
        let mut pair = Pair::new();
        pair.run(300, [true; 2]);
        let before = pair.frames();
        pair.run(600, [true, false]);
        let paused = pair.frames();
        assert_eq!(paused[1], before[1]);
        assert!(paused[0] - before[0] <= Config::rollback().max_prediction + 2);

        pair.refresh([true; 2]);
        let woken = pair.frames()[1] - paused[1];
        assert!(
            u64::from(woken) <= MAX_CATCH_UP_US / FRAME_US + 2,
            "replayed {woken} frames"
        );

        pair.run(600, [true; 2]);
        assert!(pair
            .frames()
            .iter()
            .zip(paused)
            .all(|(now, then)| now - then > 550));
        assert!(pair.sides.iter().all(|s| s.session.desync().is_none()));
    }

    #[test]
    fn the_display_rate_does_not_change_the_game_speed() {
        let mut pair = Pair::new();
        pair.run(60, [true; 2]);
        let start = pair.frames();
        // Ten seconds on a 144 Hz screen.
        for _ in 0..1440 {
            pair.now_us += 1_000_000 / 144;
            for i in 0..2 {
                pair.sides[i].advance(pair.now_us, 0);
                while let Some(packet) = pair.sides[i].outgoing(pair.now_us) {
                    pair.sides[1 - i].receive(&packet, pair.now_us);
                }
            }
        }
        for (end, start) in pair.frames().iter().zip(start) {
            assert!(
                (585..=615).contains(&(end - start)),
                "{} frames in ten seconds",
                end - start
            );
        }
    }

    #[test]
    fn input_lag_is_the_configured_delay_when_nothing_stalls() {
        let mut pair = Pair::new();
        pair.run(300, [true; 2]);
        let expected = pair.sides[0].session.input_delay() as f32 * FRAME_US as f32 / 1000.0;
        // Pacing can put two steps in one refresh or none, so allow half a frame.
        assert!((pair.sides[0].input_lag_ms() - expected).abs() < 8.4);
    }
}
