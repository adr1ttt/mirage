use mirage::{Buttons, Game};
use puck::{btn, Bot, Phase, Puck};

const THREE_MINUTES: usize = 3 * 60 * 60;

struct Match {
    end: Puck,
    goals: [u32; 2],
    longest_stall: u32,
    inputs: Vec<[Buttons; 2]>,
}

fn play(seed: u64, frames: usize) -> Match {
    let mut s = Puck::new();
    let mut bots = [Bot::new(seed, 0), Bot::new(seed, 1)];
    let mut out = Match {
        end: s.clone(),
        goals: [0; 2],
        longest_stall: 0,
        inputs: Vec::new(),
    };
    // A stall is the puck staying within 40 units of where it was.
    let (mut anchor, mut since) = (s.ball.pos, 0);
    for _ in 0..frames {
        let inputs = [bots[0].think(&s), bots[1].think(&s)];
        let was_playing = s.phase == Phase::Play;
        s.advance(inputs);
        out.inputs.push(inputs);
        match s.phase {
            Phase::Goal { by: side, .. } | Phase::Over { winner: side, .. } if was_playing => {
                out.goals[side as usize] += 1;
            }
            _ => {}
        }
        if s.phase != Phase::Play || (s.ball.pos - anchor).len().to_f32() > 40.0 {
            (anchor, since) = (s.ball.pos, 0);
        }
        since += 1;
        out.longest_stall = out.longest_stall.max(since);
    }
    out.end = s;
    out
}

/// Lengths of every completed press of `button` by `side`.
fn holds(m: &Match, side: usize, button: Buttons) -> Vec<u32> {
    let mut out = Vec::new();
    let mut run = 0;
    for inputs in &m.inputs {
        if inputs[side] & button != 0 {
            run += 1;
        } else if run > 0 {
            out.push(run);
            run = 0;
        }
    }
    out
}

#[test]
fn bots_play_a_lively_match() {
    let mut total = [0; 2];
    for seed in 0..20 {
        let m = play(seed, THREE_MINUTES);
        println!("seed {seed}: goals {:?} stall {}", m.goals, m.longest_stall);
        assert!(
            m.goals[0] > 0 && m.goals[1] > 0,
            "seed {seed}: {:?}",
            m.goals
        );
        assert!(m.longest_stall < 360, "seed {seed}: {}", m.longest_stall);
        total[0] += m.goals[0];
        total[1] += m.goals[1];
    }
    println!("total {total:?}");
    let (low, high) = (total[0].min(total[1]), total[0].max(total[1]));
    assert!(low * 3 > high * 2, "one side is favoured: {total:?}");
}

#[test]
fn bots_press_buttons_like_people() {
    let m = play(3, THREE_MINUTES);
    for side in 0..2 {
        for button in [btn::DASH, btn::KICK] {
            let taps = holds(&m, side, button);
            assert!(taps.len() > 20, "{} taps", taps.len());
            assert!(taps.iter().all(|t| (4..=7).contains(t)), "{taps:?}");
        }
        for button in [btn::UP, btn::DOWN, btn::LEFT, btn::RIGHT] {
            let mut runs = holds(&m, side, button);
            runs.sort_unstable();
            let median = runs[runs.len() / 2];
            println!("side {side} button {button}: median hold {median}");
            // Only the whistle after a goal cuts a decision short.
            let short = runs.iter().filter(|&&r| r < 5).count();
            assert!(
                short * 20 < runs.len(),
                "{short} twitches in {}",
                runs.len()
            );
            assert!((8..=40).contains(&median), "median hold {median}");
        }
    }
}

/// Pins the exact outcome so that any change to the rules, or any platform that
/// computes them differently, shows up here.
#[test]
fn a_bot_match_always_ends_in_the_same_bits() {
    let first = play(7, THREE_MINUTES).end;
    assert_eq!(first, play(7, THREE_MINUTES).end);
    assert_eq!(first.checksum(), 0x9bdc_b3eb, "{:#010x}", first.checksum());
}
