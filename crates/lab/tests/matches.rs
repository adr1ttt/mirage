use std::collections::BTreeMap;

use lab::{lockstep_delay, Cell, Duel, Mode, Net};
use mirage::Predictor;
use puck::{btn, Puck};

const SECOND: u64 = 1_000_000;
/// Shorter than the gap between driver steps, so no confirmed frame is missed
/// because two steps fell into one call.
const SLICE: u64 = 5_000;

const PERFECT: Net = Net {
    ping_ms: 0.0,
    jitter_ms: 0.0,
    loss: 0.0,
    burst: 0.0,
};
const HOME: Net = Net {
    ping_ms: 45.0,
    jitter_ms: 8.0,
    loss: 0.01,
    burst: 0.2,
};
const NASTY: Net = Net {
    ping_ms: 300.0,
    jitter_ms: 60.0,
    loss: 0.3,
    burst: 0.7,
};

fn run(duel: &mut Duel, seconds: u64) {
    for _ in 0..seconds * SECOND / SLICE {
        duel.advance(SLICE, None);
    }
}

fn assert_in_sync(duel: &Duel, label: &str) {
    for i in 0..2 {
        assert_eq!(duel.peer(i).desync(), None, "{label}: peer {i} desynced");
        assert!(
            duel.peer(i).stats().checks > 0,
            "{label}: peer {i} compared nothing"
        );
    }
}

/// Runs a match while comparing the peers' confirmed states bit for bit wherever
/// both have confirmed the same frame. Returns how many frames were compared.
fn compare_confirmed(duel: &mut Duel, seconds: u64, label: &str) -> usize {
    let mut unmatched: [BTreeMap<u32, Puck>; 2] = Default::default();
    let mut compared = 0;
    for _ in 0..seconds * SECOND / SLICE {
        duel.advance(SLICE, None);
        for i in 0..2 {
            let frame = duel.peer(i).confirmed_frame();
            let state = duel.peer(i).confirmed();
            if let Some(theirs) = unmatched[1 - i].remove(&frame) {
                assert_eq!(&theirs, state, "{label}: confirmed frame {frame} differs");
                compared += 1;
            } else {
                unmatched[i].insert(frame, state.clone());
            }
        }
        let oldest = duel
            .peer(0)
            .confirmed_frame()
            .min(duel.peer(1).confirmed_frame());
        for side in &mut unmatched {
            *side = side.split_off(&oldest);
        }
    }
    compared
}

#[test]
fn nasty_networks_never_split_the_match() {
    for seed in 0..12 {
        for predictor in [Predictor::RepeatLast, Predictor::Habit] {
            let label = format!("seed {seed}, {predictor:?}");
            let mut duel = Duel::new(Mode::Rollback, predictor, NASTY, seed);
            let compared = compare_confirmed(&mut duel, 120, &label);
            assert_in_sync(&duel, &label);
            assert!(compared > 100, "{label}: only {compared} frames compared");
            let frames = duel
                .peer(0)
                .confirmed_frame()
                .min(duel.peer(1).confirmed_frame());
            assert!(
                frames > 120 * 60 / 3,
                "{label}: only {frames} frames in two minutes"
            );
        }
    }
}

#[test]
fn lockstep_survives_the_same_networks_without_rolling_back() {
    for seed in 0..12 {
        let label = format!("seed {seed}");
        let mut duel = Duel::new(Mode::Lockstep, Predictor::RepeatLast, NASTY, seed);
        compare_confirmed(&mut duel, 120, &label);
        assert_in_sync(&duel, &label);
        assert!(duel.take_rollback().is_none());
        for i in 0..2 {
            let stats = duel.peer(i).stats();
            assert_eq!((stats.rollbacks, stats.predicted), (0, 0), "{label}");
            assert!(
                stats.frames > 120 * 60 / 3,
                "{label}: {} frames",
                stats.frames
            );
        }
    }
}

#[test]
fn a_perfect_network_barely_stalls() {
    for seed in 0..8 {
        for mode in [Mode::Lockstep, Mode::Rollback] {
            let mut duel = Duel::new(mode, Predictor::Habit, PERFECT, seed);
            run(&mut duel, 60);
            let stats = duel.peer(0).stats();
            assert!(
                stats.stalls <= 6,
                "{mode:?} seed {seed}: {} stalls",
                stats.stalls
            );
            assert!(
                (58.0..=62.0).contains(&duel.fps()),
                "{mode:?}: {} fps",
                duel.fps()
            );
        }
    }
}

#[test]
fn rollback_answers_buttons_sooner_than_lockstep() {
    let mut lag = [Mode::Lockstep, Mode::Rollback].map(|mode| {
        let mut duel = Duel::new(mode, Predictor::Habit, HOME, 3);
        run(&mut duel, 20);
        duel.input_lag_ms()
    });
    let frame_ms = mirage::FRAME_US as f32 / 1000.0;
    let promised = lockstep_delay(HOME) as f32 * frame_ms;
    assert!(
        lag[0] >= promised * 0.95,
        "lockstep {} below its own delay",
        lag[0]
    );
    lag[1] -= frame_ms;
    assert!(
        lag[1].abs() < 3.0,
        "rollback is {} ms off its one frame of delay",
        lag[1]
    );
}

#[test]
fn the_same_seed_replays_the_same_match_at_any_step_size() {
    let play = |seed, slice: u64| {
        let mut duel = Duel::new(Mode::Rollback, Predictor::Habit, NASTY, seed);
        for _ in 0..30 * SECOND / slice {
            duel.advance(slice, None);
        }
        let stats = format!("{:?}", duel.peer(0).stats());
        (duel.peer(0).state().clone(), stats, duel.input_lag_ms())
    };
    assert_eq!(play(5, 5_000), play(5, 20_000));
    assert_ne!(play(5, 5_000).0, play(6, 5_000).0);
}

#[test]
fn the_network_can_change_mid_match() {
    for mode in [Mode::Lockstep, Mode::Rollback] {
        let mut duel = Duel::new(mode, Predictor::Habit, HOME, 21);
        for round in 0..21 {
            let net = [NASTY, PERFECT, HOME][round % 3];
            duel.set_net(net);
            run(&mut duel, 3);
        }
        assert_in_sync(&duel, &format!("{mode:?}"));
        assert!(duel.fps() > 30.0, "{mode:?} ended at {} fps", duel.fps());
        if mode == Mode::Lockstep {
            assert_eq!(duel.peer(0).input_delay(), lockstep_delay(HOME));
        }
    }
}

#[test]
fn a_background_tab_does_not_replay_everything_it_missed() {
    let mut duel = Duel::new(Mode::Rollback, Predictor::Habit, HOME, 2);
    run(&mut duel, 5);
    let before = duel.peer(0).frame();
    duel.advance(3600 * SECOND, None);
    assert!(duel.peer(0).frame() - before < 20);
    duel.advance(u64::MAX, None);
    run(&mut duel, 5);
    assert_in_sync(&duel, "after the pause");
}

#[test]
fn a_dead_connection_shows_as_stalls_and_growing_lag() {
    let mut duel = Duel::new(Mode::Rollback, Predictor::Habit, HOME, 8);
    run(&mut duel, 5);
    duel.set_net(Net { loss: 1.0, ..HOME });
    run(&mut duel, 5);
    assert_eq!(duel.fps(), 0.0);
    assert!(duel.input_lag_ms() > 3000.0);
    assert_eq!(duel.strip().len(), 120);
    assert!(duel.strip().iter().all(|cell| *cell == Cell::Stall));
    duel.set_net(HOME);
    run(&mut duel, 5);
    assert_in_sync(&duel, "after reconnecting");
    assert!(duel.fps() > 55.0);
}

#[test]
fn the_viewers_buttons_move_the_viewer_on_both_screens() {
    let mut duel = Duel::new(Mode::Rollback, Predictor::Habit, HOME, 4);
    duel.advance(SECOND / 5, Some(0));
    run_with(&mut duel, SECOND, btn::UP);
    for i in 0..2 {
        let y = duel.peer(i).state().players[0].pos.y.to_f32();
        assert!(
            y < puck::H as f32 / 4.0,
            "peer {i} sees the viewer at y = {y}"
        );
    }
}

fn run_with(duel: &mut Duel, us: u64, input: mirage::Buttons) {
    for _ in 0..us / SLICE {
        duel.advance(SLICE, Some(input));
    }
}
