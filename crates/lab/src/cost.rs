//! How much processor time the engine takes. A frame lasts 16,667 µs.

use std::hint::black_box;
use std::time::{Duration, Instant};

use mirage::{Buttons, Config, Game, Predictor, Session, Tick, FRAME_US};
use puck::{Bot, Puck};

const ROUNDS: usize = 9;

pub struct Cost {
    pub advance_ns: f64,
    pub plain_tick_us: f64,
    pub rewind_us: f64,
    pub rewind_depth: u32,
}

pub fn measure(quick: bool) -> Cost {
    let scale = if quick { 1 } else { 10 };
    let script = record(3600);
    let (plain_tick_us, rewind_us, rewind_depth) = tick_costs(&script, 200 * scale);
    Cost {
        advance_ns: advance_cost(&script, 5 * scale),
        plain_tick_us,
        rewind_us,
        rewind_depth,
    }
}

/// Real bot inputs, so the timed frames contain hits, dashes and goals.
fn record(frames: usize) -> Vec<[Buttons; 2]> {
    let mut game = Puck::new();
    let mut bots = [Bot::new(1, 0), Bot::new(2, 1)];
    let mut play = || {
        let inputs = [bots[0].think(&game), bots[1].think(&game)];
        game.advance(inputs);
        inputs
    };
    (0..frames).map(|_| play()).collect()
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

/// Runs once to warm up, then takes the median of several rounds.
fn median_round(mut round: impl FnMut() -> f64) -> f64 {
    round();
    median((0..ROUNDS).map(|_| round()).collect())
}

fn advance_cost(script: &[[Buttons; 2]], repeats: usize) -> f64 {
    median_round(|| {
        let start = Instant::now();
        for _ in 0..repeats {
            let mut game = Puck::new();
            for inputs in script {
                game.advance(black_box(*inputs));
            }
            black_box(&game);
        }
        start.elapsed().as_nanos() as f64 / (repeats * script.len()) as f64
    })
}

/// Two real sessions joined by a perfect wire. To force the worst case, the wire
/// goes quiet until the viewer hits the prediction limit, then delivers
/// everything at once. Returns the median cost in µs of a frame with nothing to
/// fix, of the frame that rewinds and replays, and how deep that replay was.
fn tick_costs(script: &[[Buttons; 2]], samples: usize) -> (f64, f64, u32) {
    let config = Config {
        predictor: Predictor::RepeatLast,
        ..Config::rollback()
    };
    let limit = config.max_prediction;
    let mut pair = Pair {
        viewer: Session::new(Puck::new(), 0, config.clone()),
        opponent: Session::new(Puck::new(), 1, config),
        inputs: script.iter().cycle(),
        now_us: 0,
    };
    for _ in 0..120 {
        pair.step(true);
    }

    let (mut plain, mut rewinds, mut deepest) = (Vec::new(), Vec::new(), 0);
    while rewinds.len() < samples {
        for _ in 0..8 {
            if let (Tick::Advanced { rollback: None }, took) = pair.step(true) {
                plain.push(took.as_nanos() as f64 / 1000.0);
            }
        }
        for _ in 0..limit + 2 {
            pair.step(false);
        }
        if let (
            Tick::Advanced {
                rollback: Some(rollback),
            },
            took,
        ) = pair.step(true)
        {
            // Depth depends on when the opponent changed buttons. Only the
            // deepest replays count as the worst case.
            if rollback.depth > deepest {
                deepest = rollback.depth;
                rewinds.clear();
            }
            if rollback.depth == deepest {
                rewinds.push(took.as_nanos() as f64 / 1000.0);
            }
        }
    }
    (median(plain), median(rewinds), deepest)
}

struct Pair<'a> {
    viewer: Session<Puck>,
    opponent: Session<Puck>,
    inputs: std::iter::Cycle<std::slice::Iter<'a, [Buttons; 2]>>,
    now_us: u64,
}

impl Pair<'_> {
    /// Steps both peers and times the viewer's receive and tick.
    fn step(&mut self, connected: bool) -> (Tick<Puck>, Duration) {
        self.now_us += FRAME_US;
        let inputs = self.inputs.next().copied().unwrap_or_default();
        let to_viewer = self.opponent.packet(self.now_us);
        let to_opponent = self.viewer.packet(self.now_us);
        if connected {
            self.opponent.receive(&to_opponent, self.now_us);
        }
        self.opponent.tick(inputs[1], self.now_us);

        let start = Instant::now();
        if connected {
            self.viewer.receive(black_box(&to_viewer), self.now_us);
        }
        let tick = black_box(self.viewer.tick(inputs[0], self.now_us));
        (tick, start.elapsed())
    }
}
