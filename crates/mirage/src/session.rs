use crate::predict::{Guesser, Predictor};
use crate::wire::{self, Packet, Play};
use crate::{Buttons, Game, FRAME_US};

const MAX_DELAY: u32 = 24;
const MAX_PREDICTION: u32 = 16;
/// Saved states. Must be more than `MAX_PREDICTION`.
const SNAPSHOTS: usize = 32;
/// Remembered inputs and checksums. Neither peer can get further ahead than its
/// prediction limit plus both input delays, which stays well below this.
const HISTORY: usize = 128;
/// Real inputs further ahead than this can't come from a working peer.
const MAX_LEAD: u32 = 100;

#[derive(Clone, Debug)]
pub struct Config {
    /// Frames between pressing a button and the simulation using it.
    pub input_delay: u32,
    /// How many frames to run ahead of the newest real input before stopping to
    /// wait. Zero is plain lockstep.
    pub max_prediction: u32,
    pub predictor: Predictor,
}

impl Config {
    pub fn rollback() -> Config {
        Config {
            input_delay: 1,
            max_prediction: 16,
            predictor: Predictor::RepeatLast,
        }
    }

    pub fn lockstep(delay: u32) -> Config {
        Config {
            input_delay: delay,
            max_prediction: 0,
            predictor: Predictor::RepeatLast,
        }
    }
}

pub enum Tick<G> {
    /// The other side hasn't answered yet.
    Waiting,
    /// Too far ahead of the other player. Nothing moved, try again next step.
    Stalled,
    Advanced {
        rollback: Option<Rollback<G>>,
    },
}

pub struct Rollback<G> {
    pub depth: u32,
    /// What the current frame looked like under the wrong guess, so a renderer
    /// can blend out the jump.
    pub before: G,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub frames: u32,
    pub stalls: u32,
    pub rollbacks: u32,
    pub resimulated: u32,
    pub max_depth: u32,
    /// Remote inputs that had to be guessed, and how many guesses were wrong.
    pub predicted: u32,
    pub mispredicted: u32,
    pub rtt_ms: f32,
    pub packets_out: u32,
    pub bytes_out: u64,
    pub packets_in: u32,
    /// Checksums compared with the other side.
    pub checks: u32,
}

/// Values for recent frames, overwritten as time moves on.
struct Ring<T, const N: usize>(Vec<T>);

impl<T: Clone, const N: usize> Ring<T, N> {
    fn new(fill: T) -> Self {
        Ring(vec![fill; N])
    }
}

impl<T, const N: usize> std::ops::Index<u32> for Ring<T, N> {
    type Output = T;
    fn index(&self, frame: u32) -> &T {
        &self.0[frame as usize % N]
    }
}

impl<T, const N: usize> std::ops::IndexMut<u32> for Ring<T, N> {
    fn index_mut(&mut self, frame: u32) -> &mut T {
        &mut self.0[frame as usize % N]
    }
}

/// When the newest packet left the other side and when it got here.
#[derive(Clone, Copy)]
struct Heard {
    sent_ms: u16,
    at_us: u64,
    frame: u32,
}

pub struct Session<G> {
    config: Config,
    local: usize,
    running: bool,
    heard_hello: bool,

    frame: u32,
    /// `states[f]` is the state before frame `f` runs.
    states: Ring<G, SNAPSHOTS>,
    ours: Ring<Buttons, HISTORY>,
    /// First frame we have not chosen an input for.
    ours_end: u32,
    /// First of our frames the other side may still be missing.
    acked: u32,
    /// Real remote inputs up to `theirs_end`, and past it the guesses in use.
    theirs: Ring<Buttons, HISTORY>,
    theirs_end: u32,
    /// Oldest simulated frame that used a wrong guess.
    wrong_from: Option<u32>,
    guesser: Guesser,

    /// Checksum of each confirmed state, tagged with its frame.
    checks: Ring<(u32, u32), HISTORY>,
    their_checks: Ring<(u32, u32), HISTORY>,
    checked: u32,
    desync: Option<u32>,

    heard: Option<Heard>,
    rtt_us: Option<f64>,
    /// Measured at the start of each step on both sides, so the two compare fairly.
    lead: f64,
    their_lead: f64,
    pace: f64,
    stats: Stats,
}

impl<G: Game> Session<G> {
    /// `local` is which player this machine controls, 0 or 1. Both sides must
    /// start from the same game state.
    pub fn new(game: G, local: usize, config: Config) -> Self {
        assert!(local < 2);
        assert!(config.input_delay <= MAX_DELAY);
        assert!(config.max_prediction <= MAX_PREDICTION);
        let sum = game.checksum();
        Session {
            local,
            running: false,
            heard_hello: false,
            frame: 0,
            states: Ring::new(game),
            ours: Ring::new(0),
            // The first `input_delay` frames have no input behind them.
            ours_end: config.input_delay,
            acked: 0,
            theirs: Ring::new(0),
            theirs_end: 0,
            wrong_from: None,
            guesser: Guesser::new(config.predictor, MAX_PREDICTION as usize),
            checks: Ring::new((0, sum)),
            their_checks: Ring::new((0, sum)),
            checked: 0,
            desync: None,
            heard: None,
            rtt_us: None,
            lead: 0.0,
            their_lead: 0.0,
            pace: 1.0,
            stats: Stats::default(),
            config,
        }
    }

    pub fn receive(&mut self, packet: &[u8], now_us: u64) {
        match wire::decode(packet) {
            Some(Packet::Hello { heard, game }) if game == self.checks[0].1 || self.running => {
                self.heard_hello = true;
                self.running |= heard;
            }
            Some(Packet::Play(play)) => self.receive_play(play, now_us),
            _ => {}
        }
    }

    fn receive_play(&mut self, play: Play, now_us: u64) {
        let end = play.start.saturating_add(play.inputs.len() as u32);
        if play.ack > self.ours_end || end > self.frame + MAX_LEAD {
            return;
        }
        self.running = true;
        self.stats.packets_in += 1;
        self.acked = self.acked.max(play.ack);
        self.take_inputs(play.start, &play.inputs);
        self.take_timing(&play, now_us);

        let (frame, sum) = play.check;
        self.their_checks[frame] = (frame, sum);
        self.compare(frame);
    }

    fn take_inputs(&mut self, start: u32, inputs: &[Buttons]) {
        let known = self.theirs_end;
        if start > known || start as usize + inputs.len() <= known as usize {
            return;
        }
        for &input in &inputs[(known - start) as usize..] {
            let f = self.theirs_end;
            if f < self.frame {
                self.stats.predicted += 1;
                if self.theirs[f] != input {
                    self.stats.mispredicted += 1;
                    self.wrong_from.get_or_insert(f);
                }
            }
            self.theirs[f] = input;
            self.guesser.observe(input);
            self.theirs_end += 1;
        }
        self.guesser.plan();
    }

    fn take_timing(&mut self, play: &Play, now_us: u64) {
        let newest = self
            .heard
            .is_none_or(|h| (play.sent_ms.wrapping_sub(h.sent_ms) as i16) > 0);
        if !newest {
            return;
        }
        self.heard = Some(Heard {
            sent_ms: play.sent_ms,
            at_us: now_us,
            frame: play.frame,
        });
        self.their_lead = play.lead as f64 / 4.0;
        if let Some(echo) = play.echo_ms {
            let sample = millis(now_us).wrapping_sub(echo) as f64 * 1000.0;
            let rtt = self.rtt_us.map_or(sample, |r| r + (sample - r) * 0.1);
            self.rtt_us = Some(rtt);
            self.stats.rtt_ms = (rtt / 1000.0) as f32;
        }
    }

    /// Runs one frame if possible. Call at 60 Hz scaled by `pace`.
    pub fn tick(&mut self, local_input: Buttons, now_us: u64) -> Tick<G> {
        if !self.running {
            return Tick::Waiting;
        }
        self.update_pace(now_us);

        if self.frame >= self.theirs_end + self.config.max_prediction {
            // With no delay at all the other side is waiting for this very input.
            if self.ours_end <= self.frame {
                self.choose_input(local_input);
            }
            self.stats.stalls += 1;
            return Tick::Stalled;
        }

        while self.ours_end <= self.frame + self.config.input_delay {
            self.choose_input(local_input);
        }
        let mut rollback = self.rewind();
        self.confirm();
        self.simulate();
        self.stats.frames += 1;
        self.confirm();

        // Carry the wrong timeline forward too, so both show the same frame.
        if let Some(r) = &mut rollback {
            r.before.advance(self.inputs(self.frame - 1));
        }
        Tick::Advanced { rollback }
    }

    fn choose_input(&mut self, input: Buttons) {
        self.ours[self.ours_end] = input;
        self.ours_end += 1;
    }

    fn rewind(&mut self) -> Option<Rollback<G>> {
        let from = self.wrong_from.take()?;
        let present = self.frame;
        let before = self.state().clone();
        self.frame = from;
        while self.frame < present {
            self.simulate();
        }
        let depth = present - from;
        self.stats.rollbacks += 1;
        self.stats.resimulated += depth;
        self.stats.max_depth = self.stats.max_depth.max(depth);
        Some(Rollback { depth, before })
    }

    fn simulate(&mut self) {
        if self.frame >= self.theirs_end {
            let ahead = (self.frame - self.theirs_end) as usize;
            self.theirs[self.frame] = self.guesser.guess(ahead);
        }
        let mut next = self.state().clone();
        next.advance(self.inputs(self.frame));
        self.frame += 1;
        self.states[self.frame] = next;
    }

    fn inputs(&self, frame: u32) -> [Buttons; 2] {
        let mut inputs = [self.theirs[frame]; 2];
        inputs[self.local] = self.ours[frame];
        inputs
    }

    /// Checksums every state that has just become final.
    fn confirm(&mut self) {
        while self.checked < self.confirmed_frame() {
            self.checked += 1;
            self.checks[self.checked] = (self.checked, self.states[self.checked].checksum());
            self.compare(self.checked);
        }
    }

    fn compare(&mut self, frame: u32) {
        let (ours, theirs) = (self.checks[frame], self.their_checks[frame]);
        if frame == 0 || ours.0 != frame || theirs.0 != frame {
            return;
        }
        self.stats.checks += 1;
        if ours.1 != theirs.1 {
            self.desync.get_or_insert(frame);
        }
    }

    /// How many frames we are ahead of our best estimate of the other side.
    fn measure_lead(&self, now_us: u64) -> f64 {
        let Some(heard) = self.heard else {
            return 0.0;
        };
        let age = now_us.saturating_sub(heard.at_us) as f64 + self.rtt_us.unwrap_or(0.0) / 2.0;
        self.frame as f64 - heard.frame as f64 - age / FRAME_US as f64
    }

    fn update_pace(&mut self, now_us: u64) {
        // An uneven route shifts both estimates by the same amount, so halving
        // the difference cancels it.
        self.lead = self.measure_lead(now_us);
        let ahead = (self.lead - self.their_lead) / 2.0;
        let target = 1.0 - (ahead * 0.02).clamp(-0.05, 0.05);
        self.pace += (target - self.pace) * 0.1;
    }

    /// The next packet to send. Call once per step, even while waiting.
    pub fn packet(&mut self, now_us: u64) -> Vec<u8> {
        let packet = if self.running {
            Packet::Play(Play {
                frame: self.frame,
                ack: self.theirs_end,
                sent_ms: millis(now_us),
                echo_ms: self.heard.map(|h| {
                    let held = now_us.saturating_sub(h.at_us) / 1000;
                    h.sent_ms.wrapping_add(held as u16)
                }),
                lead: (self.lead * 4.0).round() as i8,
                check: self.checks[self.checked],
                start: self.acked,
                inputs: (self.acked..self.ours_end)
                    .take(wire::MAX_INPUTS)
                    .map(|f| self.ours[f])
                    .collect(),
            })
        } else {
            Packet::Hello {
                heard: self.heard_hello,
                game: self.checks[0].1,
            }
        };
        let bytes = wire::encode(&packet);
        self.stats.packets_out += 1;
        self.stats.bytes_out += bytes.len() as u64;
        bytes
    }

    /// The present, partly built on guesses.
    pub fn state(&self) -> &G {
        &self.states[self.frame]
    }

    /// The newest state built only from real inputs.
    pub fn confirmed(&self) -> &G {
        &self.states[self.confirmed_frame()]
    }

    pub fn frame(&self) -> u32 {
        self.frame
    }

    pub fn confirmed_frame(&self) -> u32 {
        let known = self.theirs_end.min(self.frame);
        self.wrong_from.map_or(known, |f| f.min(known))
    }

    /// Clock multiplier that keeps the two sides level.
    pub fn pace(&self) -> f64 {
        self.pace
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// First compared frame where the two sides disagreed. Means the game isn't
    /// deterministic, or one side was changed.
    pub fn desync(&self) -> Option<u32> {
        self.desync
    }

    pub fn input_delay(&self) -> u32 {
        self.config.input_delay
    }

    /// Takes effect over the next few frames: a longer delay repeats an input,
    /// a shorter one skips some.
    pub fn set_input_delay(&mut self, frames: u32) {
        self.config.input_delay = frames.min(MAX_DELAY);
    }

    pub fn stats(&self) -> &Stats {
        &self.stats
    }
}

fn millis(us: u64) -> u16 {
    (us / 1000) as u16
}
