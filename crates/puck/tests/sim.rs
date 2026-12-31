use mirage::fixed::{Fx, V2};
use mirage::rng::Rng;
use mirage::{Buttons, Game};
use puck::{btn, Phase, Puck, BALL_R, CORNER, GOAL_BOTTOM, GOAL_DEPTH, GOAL_TOP, H, PLAYER_R, W};

fn at(x: i32, y: i32) -> V2 {
    V2::new(Fx::from_int(x), Fx::from_int(y))
}

/// The same match seen from the other end of the rink.
fn mirrored(s: &Puck) -> Puck {
    let flip_pos = |p: V2| V2::new(Fx::from_int(W) - p.x, p.y);
    let flip_vel = |v: V2| V2::new(-v.x, v.y);
    let mut m = s.clone();
    m.players.swap(0, 1);
    m.score.swap(0, 1);
    for p in &mut m.players {
        p.pos = flip_pos(p.pos);
        p.vel = flip_vel(p.vel);
        p.held = flip_buttons(p.held);
    }
    m.ball.pos = flip_pos(s.ball.pos);
    m.ball.vel = flip_vel(s.ball.vel);
    match &mut m.phase {
        Phase::Play => {}
        Phase::Goal { by: side, .. } | Phase::Over { winner: side, .. } => *side = 1 - *side,
    }
    m
}

fn flip_buttons(b: Buttons) -> Buttons {
    let mut out = b & !(btn::LEFT | btn::RIGHT);
    if b & btn::LEFT != 0 {
        out |= btn::RIGHT;
    }
    if b & btn::RIGHT != 0 {
        out |= btn::LEFT;
    }
    out
}

/// Random buttons held for random lengths, leaning towards the puck so that
/// contacts are common.
struct Masher {
    rng: Rng,
    now: Buttons,
    left: u32,
}

impl Masher {
    fn new(seed: u64) -> Masher {
        Masher {
            rng: Rng::new(seed),
            now: 0,
            left: 0,
        }
    }

    fn next(&mut self, s: &Puck, side: usize) -> Buttons {
        if self.left == 0 {
            self.left = 1 + self.rng.below(15);
            self.now = self.rng.below(64) as Buttons;
            if self.rng.chance(0.6) {
                let (me, ball) = (s.players[side].pos, s.ball.pos);
                self.now &= btn::DASH | btn::KICK;
                self.now |= if ball.x > me.x { btn::RIGHT } else { btn::LEFT };
                self.now |= if ball.y > me.y { btn::DOWN } else { btn::UP };
            }
        }
        self.left -= 1;
        self.now
    }
}

#[test]
fn everything_stays_in_bounds_under_random_play() {
    let mut goals = 0;
    for seed in 0..10 {
        let mut s = Puck::new();
        let mut hands = [Masher::new(seed), Masher::new(seed + 1000)];
        for _ in 0..20_000 {
            let before = s.clone();
            let inputs = [hands[0].next(&s, 0), hands[1].next(&s, 1)];
            s.advance(inputs);
            let ball = s.ball.pos;
            let in_rink = ball.x >= Fx::from_int(BALL_R)
                && ball.x <= Fx::from_int(W - BALL_R)
                && ball.y >= Fx::from_int(BALL_R)
                && ball.y <= Fx::from_int(H - BALL_R);
            let in_net = ball.x >= Fx::from_int(BALL_R - GOAL_DEPTH)
                && ball.x <= Fx::from_int(W + GOAL_DEPTH - BALL_R)
                && ball.y >= Fx::from_int(GOAL_TOP + BALL_R)
                && ball.y <= Fx::from_int(GOAL_BOTTOM - BALL_R);
            assert!(in_rink || in_net, "puck escaped to {ball:?} (seed {seed})");
            for p in &s.players {
                assert!(p.pos.x >= Fx::from_int(PLAYER_R) && p.pos.x <= Fx::from_int(W - PLAYER_R));
                assert!(p.pos.y >= Fx::from_int(PLAYER_R) && p.pos.y <= Fx::from_int(H - PLAYER_R));
            }
            if before.phase == Phase::Play {
                let jump = (ball - before.ball.pos).len();
                assert!(jump < Fx::from_int(60), "puck teleported {jump:?}");
                goals += (s.phase != Phase::Play) as u32;
            }
        }
    }
    assert!(goals > 10, "random play only covered {goals} goals");
}

#[test]
fn both_sides_play_by_the_same_rules() {
    for seed in 0..10 {
        let mut s = Puck::new();
        let mut m = mirrored(&s);
        let mut hands = [Masher::new(seed), Masher::new(seed + 1000)];
        for frame in 0..10_000 {
            let [a, b] = [hands[0].next(&s, 0), hands[1].next(&s, 1)];
            s.advance([a, b]);
            m.advance([flip_buttons(b), flip_buttons(a)]);
            assert_eq!(mirrored(&s), m, "seed {seed} frame {frame}");
        }
    }
}

#[test]
fn diagonal_running_is_no_faster_than_straight() {
    let speed = |buttons| {
        let mut s = Puck::new();
        s.players[0].pos = at(200, 150);
        for _ in 0..25 {
            s.advance([buttons, 0]);
        }
        s.players[0].vel.len()
    };
    let (straight, diagonal) = (speed(btn::RIGHT), speed(btn::RIGHT | btn::DOWN));
    assert!(straight > Fx::from_int(6));
    assert!((straight - diagonal).abs() < Fx::from_ratio(1, 100));
}

#[test]
fn dash_and_kick_need_a_fresh_press() {
    let both = btn::DASH | btn::KICK;
    let mut s = Puck::new();
    let mut dashes = 0;
    let mut kicks = 0;
    let mut press = |s: &mut Puck, buttons, frames| {
        for _ in 0..frames {
            let before = s.players[0];
            s.advance([buttons, 0]);
            dashes += (s.players[0].dash_cd > before.dash_cd) as u32;
            kicks += (s.players[0].kick_cd > before.kick_cd) as u32;
        }
        (dashes, kicks)
    };
    assert_eq!(press(&mut s, both, 120), (1, 1), "holding never repeats");
    assert_eq!(press(&mut s, 0, 1), (1, 1));
    assert_eq!(press(&mut s, both, 1), (2, 2), "a new press works");
    press(&mut s, 0, 25);
    assert_eq!(press(&mut s, both, 1), (2, 3), "dash is still cooling down");
}

#[test]
fn a_dash_covers_ground() {
    let run = |buttons| {
        let mut s = Puck::new();
        s.players[0].pos = at(100, 100);
        for _ in 0..10 {
            s.advance([buttons, 0]);
        }
        s.players[0].pos.x
    };
    assert!(run(btn::RIGHT | btn::DASH) > run(btn::RIGHT) + Fx::from_int(40));
}

#[test]
fn kick_sends_the_puck_away_and_follows_the_stick() {
    let shot = |buttons| {
        let mut s = Puck::new();
        s.players[0].pos = s.ball.pos - at(40, 0);
        s.advance([btn::KICK | buttons, 0]);
        s.ball.vel
    };
    let flat = shot(0);
    assert!(flat.x > Fx::from_int(12) && flat.y == Fx::ZERO);
    let steered = shot(btn::UP);
    assert!(steered.x > Fx::from_int(5) && steered.y < Fx::from_int(-5));

    let mut far = Puck::new();
    far.advance([btn::KICK, 0]);
    assert_eq!(far.ball.vel, V2::ZERO, "out of reach");
}

#[test]
fn a_flat_out_puck_cannot_pass_through_a_dashing_player() {
    for offset in 0..30 {
        let mut s = Puck::new();
        s.players[0].pos = at(300, 270);
        s.players[1].pos = at(900, 100);
        s.ball.pos = at(450 + offset, 270);
        s.ball.vel = at(-15, 0);
        for frame in 0..30 {
            s.advance([
                if frame == 4 {
                    btn::DASH | btn::RIGHT
                } else {
                    0
                },
                0,
            ]);
            assert!(s.ball.pos.x > s.players[0].pos.x);
        }
    }
}

#[test]
fn a_puck_left_in_a_corner_slides_out() {
    for (x, y) in [(0, 0), (W, 0), (0, H), (W, H)] {
        let mut s = Puck::new();
        // Player 0 leans into the corner the whole time.
        let lean =
            if x == 0 { btn::LEFT } else { btn::RIGHT } | if y == 0 { btn::UP } else { btn::DOWN };
        s.players[0].pos = at((x - 60).abs(), (y - 60).abs());
        s.ball.pos = at(x.clamp(BALL_R, W - BALL_R), y.clamp(BALL_R, H - BALL_R));
        let left = (0..180).any(|_| {
            s.advance([lean, 0]);
            let gap = |p: Fx, size| p.min(Fx::from_int(size) - p);
            gap(s.ball.pos.x, W) + gap(s.ball.pos.y, H) > Fx::from_int(CORNER)
        });
        assert!(left, "stuck at {:?}", s.ball);
    }
}

/// Puts the puck in front of `by`'s target with nobody in the way.
fn score(s: &mut Puck, by: usize) {
    let sign = if by == 0 { 1 } else { -1 };
    s.players[0].pos = at(400, 60);
    s.players[1].pos = at(560, 60);
    s.ball.pos = at(W / 2 + sign * 400, H / 2);
    s.ball.vel = at(sign * 10, 0);
    for _ in 0..30 {
        s.advance([0, 0]);
        if s.phase != Phase::Play {
            return;
        }
    }
    panic!("no goal");
}

fn frames_until_play(s: &mut Puck) -> u32 {
    let mut n = 0;
    while s.phase != Phase::Play {
        s.advance([btn::RIGHT, btn::LEFT]);
        n += 1;
    }
    n
}

#[test]
fn goals_lead_to_kick_offs_and_five_wins() {
    let mut s = Puck::new();
    score(&mut s, 1);
    assert_eq!(s.score, [0, 1]);
    assert_eq!(s.phase, Phase::Goal { by: 1, t: 70 });
    assert_eq!(frames_until_play(&mut s), 70);
    assert_eq!(s.score, [0, 1]);
    assert_eq!(s.ball.pos, at(W / 2 - 60, H / 2), "loser's side");

    for goals in 1..5 {
        score(&mut s, 0);
        assert_eq!(s.score, [goals, 1]);
        assert_eq!(s.phase, Phase::Goal { by: 0, t: 70 });
        frames_until_play(&mut s);
    }
    score(&mut s, 0);
    assert_eq!(s.score, [5, 1]);
    assert_eq!(s.phase, Phase::Over { winner: 0, t: 180 });
    assert_eq!(frames_until_play(&mut s), 180);
    assert_eq!(s.score, [0, 0]);
    assert_eq!(s.ball.pos, at(W / 2, H / 2));
}

#[test]
fn checksum_notices_the_smallest_change() {
    let base = Puck::new();
    let edits: [fn(&mut Puck); 8] = [
        |s| s.ball.vel.y = Fx::from_raw(1),
        |s| s.players[1].pos.x += Fx::from_raw(1),
        |s| s.players[0].dash_cd = 1,
        |s| s.players[0].dash_t = 1,
        |s| s.players[1].held = 1,
        |s| s.score = [0, 1],
        |s| s.phase = Phase::Goal { by: 0, t: 1 },
        |s| s.frame = 1,
    ];
    let mut sums = vec![base.checksum()];
    for edit in edits {
        let mut s = base.clone();
        edit(&mut s);
        sums.push(s.checksum());
    }
    sums.sort_unstable();
    sums.dedup();
    assert_eq!(sums.len(), 9);
}
