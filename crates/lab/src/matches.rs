//! Plays bot-against-bot matches and adds up what the viewer went through.

use std::ops::AddAssign;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use lab::{Duel, Mode, Net};
use mirage::fixed::V2;
use mirage::Predictor;

const SECOND_US: u64 = 1_000_000;
/// Shorter than the gap between driver steps, so each rollback is seen alone and
/// compared with the very state that replaced it.
const SLICE_US: u64 = 5_000;

#[derive(Clone, Copy)]
pub struct Job {
    pub mode: Mode,
    pub predictor: Predictor,
    pub net: Net,
}

/// Sums over seeds, from the viewer's side.
#[derive(Clone, Copy, Default)]
pub struct Totals {
    seconds: f64,
    frames: f64,
    stalls: f64,
    rollbacks: f64,
    resimulated: f64,
    max_depth: u32,
    bytes: f64,
    predicted: f64,
    mispredicted: f64,
    lag_ms: f64,
    lag_samples: f64,
    opponent_jump: f64,
    puck_jump: f64,
    pub desyncs: u32,
}

impl Totals {
    pub fn lag_ms(&self) -> f64 {
        self.lag_ms / self.lag_samples
    }
    pub fn fps(&self) -> f64 {
        self.frames / self.seconds
    }
    pub fn stall_percent(&self) -> f64 {
        100.0 * self.stalls / (self.frames + self.stalls)
    }
    pub fn rollbacks_per_second(&self) -> f64 {
        self.rollbacks / self.seconds
    }
    pub fn mean_depth(&self) -> f64 {
        self.resimulated / self.rollbacks
    }
    pub fn max_depth(&self) -> f64 {
        self.max_depth as f64
    }
    pub fn bytes_per_second(&self) -> f64 {
        self.bytes / self.seconds
    }
    pub fn mispredicted_percent(&self) -> f64 {
        100.0 * self.mispredicted / self.predicted
    }
    pub fn opponent_jump(&self) -> f64 {
        self.opponent_jump / self.rollbacks
    }
    pub fn puck_jump(&self) -> f64 {
        self.puck_jump / self.rollbacks
    }
    /// Opponent plus puck, so fewer but larger jumps can't pass for an improvement.
    pub fn jump_per_second(&self) -> f64 {
        (self.opponent_jump + self.puck_jump) / self.seconds
    }
}

impl AddAssign for Totals {
    fn add_assign(&mut self, o: Totals) {
        self.seconds += o.seconds;
        self.frames += o.frames;
        self.stalls += o.stalls;
        self.rollbacks += o.rollbacks;
        self.resimulated += o.resimulated;
        self.max_depth = self.max_depth.max(o.max_depth);
        self.bytes += o.bytes;
        self.predicted += o.predicted;
        self.mispredicted += o.mispredicted;
        self.lag_ms += o.lag_ms;
        self.lag_samples += o.lag_samples;
        self.opponent_jump += o.opponent_jump;
        self.puck_jump += o.puck_jump;
        self.desyncs += o.desyncs;
    }
}

fn play(job: Job, seed: u64, seconds: u64) -> Totals {
    let mut duel = Duel::new(job.mode, job.predictor, job.net, seed);
    let mut totals = Totals {
        seconds: seconds as f64,
        ..Totals::default()
    };
    for _ in 0..seconds {
        for _ in 0..SECOND_US / SLICE_US {
            duel.advance(SLICE_US, None);
            if let Some(rollback) = duel.take_rollback() {
                let (guess, real) = (&rollback.before, duel.peer(0).state());
                totals.opponent_jump += distance(guess.players[1].pos, real.players[1].pos);
                totals.puck_jump += distance(guess.ball.pos, real.ball.pos);
            }
        }
        totals.lag_ms += duel.input_lag_ms() as f64;
        totals.lag_samples += 1.0;
    }
    let stats = duel.peer(0).stats();
    totals.frames = stats.frames.into();
    totals.stalls = stats.stalls.into();
    totals.rollbacks = stats.rollbacks.into();
    totals.resimulated = stats.resimulated.into();
    totals.max_depth = stats.max_depth;
    totals.bytes = stats.bytes_out as f64;
    totals.predicted = stats.predicted.into();
    totals.mispredicted = stats.mispredicted.into();
    totals.desyncs = (0..2).any(|i| duel.peer(i).desync().is_some()).into();
    totals
}

fn distance(a: V2, b: V2) -> f64 {
    (a - b).len().to_f32().into()
}

/// Plays every job with seeds `0..seeds`, spread over all cores.
pub fn play_all(jobs: &[Job], seeds: u64, seconds: u64) -> Vec<Totals> {
    let matches: Vec<(usize, u64)> = (0..jobs.len())
        .flat_map(|job| (0..seeds).map(move |seed| (job, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    let worker = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(&(job, seed)) = matches.get(index) else {
                return done;
            };
            done.push((index, play(jobs[job], seed, seconds)));
        }
    };
    let threads = thread::available_parallelism().map_or(1, |n| n.get());
    let mut results: Vec<(usize, Totals)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(worker)).collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("a match panicked"))
            .collect()
    });

    // Adding floats in a fixed order keeps the output identical between runs.
    results.sort_by_key(|(index, _)| *index);
    let mut sums = vec![Totals::default(); jobs.len()];
    for (index, totals) in results {
        sums[matches[index].0] += totals;
    }
    sums
}
