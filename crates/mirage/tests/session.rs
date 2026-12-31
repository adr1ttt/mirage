use mirage::rng::Rng;
use mirage::{Buttons, Config, Game, Predictor, Session, Tick, FRAME_US};

/// Mixes every input into the state in order, so a single wrong, missing or
/// swapped input changes everything after it.
#[derive(Clone, PartialEq, Debug)]
struct Tape(u32);

impl Game for Tape {
    fn advance(&mut self, [a, b]: [Buttons; 2]) {
        self.0 = (self.0.rotate_left(5) ^ a as u32 ^ (b as u32) << 16).wrapping_mul(0x9e37_79b1);
    }

    fn checksum(&self) -> u32 {
        self.0
    }
}

struct Pipe {
    rng: Rng,
    loss: f64,
    delay: (u32, u32),
    queue: Vec<(u32, Vec<u8>)>,
}

impl Pipe {
    fn send(&mut self, step: u32, packet: Vec<u8>) {
        if !self.rng.chance(self.loss) {
            let due = step + self.delay.0 + self.rng.below(self.delay.1 + 1);
            self.queue.push((due, packet));
        }
    }

    fn take(&mut self, step: u32) -> Vec<Vec<u8>> {
        let (due, later) = self.queue.drain(..).partition(|(at, _)| *at <= step);
        self.queue = later;
        due.into_iter().map(|(_, p): (u32, _)| p).collect()
    }
}

struct Pair {
    peers: [Session<Tape>; 2],
    pipes: [Pipe; 2],
    rng: Rng,
    held: [Buttons; 2],
    step: u32,
}

impl Pair {
    fn new(config: [Config; 2], delay: (u32, u32), loss: f64, seed: u64) -> Pair {
        let pipe = |n| Pipe {
            rng: Rng::new(seed ^ n),
            loss,
            delay,
            queue: vec![],
        };
        let [a, b] = config;
        Pair {
            peers: [Session::new(Tape(1), 0, a), Session::new(Tape(1), 1, b)],
            pipes: [pipe(11), pipe(22)],
            rng: Rng::new(seed ^ 33),
            held: [0; 2],
            step: 0,
        }
    }

    fn step(&mut self) {
        let now = self.step as u64 * FRAME_US;
        for i in 0..2 {
            for packet in self.pipes[1 - i].take(self.step) {
                self.peers[i].receive(&packet, now);
            }
            if self.rng.chance(0.15) {
                self.held[i] = self.rng.below(64) as Buttons;
            }
            self.peers[i].tick(self.held[i], now);
            let packet = self.peers[i].packet(now);
            self.pipes[i].send(self.step, packet);
        }
        self.step += 1;
    }

    fn assert_in_sync(&self) {
        for p in &self.peers {
            assert_eq!(p.desync(), None);
            assert!(p.stats().checks > 100, "only {} checks", p.stats().checks);
        }
    }
}

#[test]
fn peers_agree_on_awful_networks() {
    for seed in 0..60 {
        let predictor = [Predictor::RepeatLast, Predictor::Habit][seed as usize % 2];
        let config = Config {
            predictor,
            max_prediction: 4 + seed as u32 % 13,
            input_delay: seed as u32 % 4,
        };
        let delay = (seed as u32 % 9, 6);
        let mut pair = Pair::new([config.clone(), config], delay, 0.3, seed);
        for _ in 0..4000 {
            pair.step();
        }
        pair.assert_in_sync();
        assert!(pair.peers[0].stats().rollbacks > 0);
    }
}

#[test]
fn lockstep_never_guesses() {
    for delay in [0, 3] {
        let config = Config::lockstep(delay);
        let mut pair = Pair::new([config.clone(), config], (1, 2), 0.1, 5);
        for _ in 0..3000 {
            pair.step();
        }
        pair.assert_in_sync();
        let stats = pair.peers[0].stats();
        assert_eq!((stats.predicted, stats.rollbacks), (0, 0));
        assert!(stats.frames > 500);
    }
}

#[test]
fn input_delay_can_change_mid_match() {
    let mut pair = Pair::new([Config::rollback(), Config::lockstep(8)], (4, 3), 0.1, 9);
    for i in 0..6000 {
        if i % 50 == 0 {
            let frames = pair.rng.below(25);
            pair.peers[i / 50 % 2].set_input_delay(frames);
        }
        pair.step();
    }
    pair.assert_in_sync();
}

#[test]
fn a_dead_link_stalls_and_then_recovers() {
    let mut pair = Pair::new([Config::rollback(), Config::rollback()], (3, 2), 0.0, 1);
    for _ in 0..300 {
        pair.step();
    }
    let before = pair.peers[0].frame();
    pair.pipes.iter_mut().for_each(|p| p.loss = 1.0);
    for _ in 0..600 {
        pair.step();
    }
    let ran = pair.peers[0].frame() - before;
    assert!(ran <= 24, "ran {ran} frames without the other player");
    pair.pipes.iter_mut().for_each(|p| p.loss = 0.0);
    for _ in 0..600 {
        pair.step();
    }
    assert!(pair.peers[0].frame() > before + 550);
    pair.assert_in_sync();
}

#[test]
fn a_rollback_reports_the_wrong_guess_at_the_same_frame() {
    let config = Config {
        input_delay: 0,
        ..Config::rollback()
    };
    let mut a = Session::new(Tape(1), 0, config.clone());
    let mut b = Session::new(Tape(1), 1, config);
    for _ in 0..2 {
        let (pa, pb) = (a.packet(0), b.packet(0));
        a.receive(&pb, 0);
        b.receive(&pa, 0);
    }
    for _ in 0..5 {
        a.tick(1, 0);
    }
    b.tick(8, 0);
    a.receive(&b.packet(0), 0);
    let Tick::Advanced { rollback: Some(r) } = a.tick(1, 0) else {
        panic!("expected a rollback");
    };
    assert_eq!(r.depth, 5);
    // Frames 1 to 5 were guessed as 0 before, then as 8 after. The sixth frame
    // uses the new guess on both timelines.
    let run = |theirs: [Buttons; 6]| {
        let mut t = Tape(1);
        theirs.into_iter().for_each(|b| t.advance([1, b]));
        t
    };
    assert_eq!(r.before, run([0, 0, 0, 0, 0, 8]));
    assert_eq!(*a.state(), run([8; 6]));
}

/// A game that reads something outside its state, as a careless one might.
#[derive(Clone)]
struct Leaky(Tape, u32);

impl Game for Leaky {
    fn advance(&mut self, inputs: [Buttons; 2]) {
        self.0.advance(inputs);
        self.0 .0 ^= self.1;
    }

    fn checksum(&self) -> u32 {
        self.0.checksum()
    }
}

#[test]
fn a_nondeterministic_game_is_caught() {
    let mut a = Session::new(Leaky(Tape(1), 0), 0, Config::rollback());
    let mut b = Session::new(Leaky(Tape(1), 1), 1, Config::rollback());
    for step in 0..20 {
        let now = step * FRAME_US;
        a.tick(0, now);
        b.tick(0, now);
        let (pa, pb) = (a.packet(now), b.packet(now));
        a.receive(&pb, now);
        b.receive(&pa, now);
    }
    // Packets carry only the newest checksum, so the first one compared may
    // come a frame or two after the split.
    for peer in [a, b] {
        assert!(peer.desync().is_some_and(|f| f <= 3), "{:?}", peer.desync());
    }
}

#[test]
fn clocks_drift_back_together() {
    // One peer starts 10 frames late; pace should close the gap.
    let mut a = Session::new(Tape(1), 0, Config::rollback());
    let mut b = Session::new(Tape(1), 1, Config::rollback());
    let mut wires: [Vec<(u64, Vec<u8>)>; 2] = [vec![], vec![]];
    let mut clock = [0.0, -10.0 * FRAME_US as f64];
    let ms = 1000;
    for now in (0..30_000 * ms).step_by(ms as usize) {
        for i in 0..2 {
            let peer = if i == 0 { &mut a } else { &mut b };
            clock[i] += ms as f64 * peer.pace();
            if clock[i] < FRAME_US as f64 {
                continue;
            }
            clock[i] -= FRAME_US as f64;
            wires[1 - i].retain(|(at, packet)| {
                let due = *at <= now;
                if due {
                    peer.receive(packet, now);
                }
                !due
            });
            peer.tick(0, now);
            wires[i].push((now + 40 * ms, peer.packet(now)));
        }
    }
    assert!(
        a.frame().abs_diff(b.frame()) <= 1,
        "{} {}",
        a.frame(),
        b.frame()
    );
    // 80 ms on the wire, plus up to a frame at each end waiting to be read.
    assert!(
        (80.0..=114.0).contains(&a.stats().rtt_ms),
        "{}",
        a.stats().rtt_ms
    );
}
