use mirage::fixed::{Fx, V2};
use mirage::{Buttons, Game};

use crate::{btn, BALL_R, CORNER, GOAL_BOTTOM, GOAL_DEPTH, GOAL_TOP, H, PLAYER_R, W, WIN_SCORE};

const ACCEL: Fx = Fx::from_ratio(95, 100);
const PLAYER_DRAG: Fx = Fx::from_ratio(87, 100);
const PLAYER_MAX: Fx = Fx::from_int(13);
const DASH_SPEED: Fx = Fx::from_ratio(25, 2);
const DASH_FRAMES: u8 = 8;
const DASH_COOLDOWN: u8 = 45;

const KICK_SPEED: Fx = Fx::from_ratio(27, 2);
const KICK_REACH: Fx = Fx::from_int(PLAYER_R + BALL_R + 14);
const KICK_FRAMES: u8 = 6;
const KICK_COOLDOWN: u8 = 20;
/// Weight of the held direction against the straight line from player to puck.
const KICK_STEER: Fx = Fx::from_ratio(9, 10);
const KICK_CARRY: Fx = Fx::from_ratio(1, 4);

const BALL_DRAG: Fx = Fx::from_ratio(988, 1000);
const BALL_MAX: Fx = Fx::from_int(15);
const WALL_BOUNCE: Fx = Fx::from_ratio(85, 100);
const NET_BOUNCE: Fx = Fx::from_ratio(1, 5);
const PLAYER_WALL_BOUNCE: Fx = Fx::from_ratio(3, 10);

/// Closing speed kept after a hit, as 1 + restitution.
const BODY_HIT: Fx = Fx::from_ratio(16, 10);
const BALL_HIT: Fx = Fx::from_ratio(16, 10);
/// A player weighs four pucks: the puck takes 4/5 of the change, the player 1/5.
const BALL_SHARE: Fx = Fx::from_ratio(4, 5);
const PLAYER_SHARE: Fx = Fx::from_ratio(1, 5);

const CORNER_SLOPE: V2 = V2::new(Fx::from_ratio(16, 100), Fx::from_ratio(8, 100));
const NET_SLOPE: Fx = Fx::from_ratio(2, 10);

/// The fastest closing speed is BALL_MAX + PLAYER_MAX = 28 a frame. At 14 a
/// step nothing can skip past a 34 unit contact distance.
const STEPS: usize = 2;
const STEP: Fx = Fx::from_ratio(1, STEPS as i32);

const HALF: Fx = Fx::from_ratio(1, 2);
/// 1/sqrt(2)
const DIAGONAL: Fx = Fx::from_ratio(70_711, 100_000);

const GOAL_FRAMES: u8 = 70;
const OVER_FRAMES: u8 = 180;
const KICKOFF_SHIFT: i32 = 60;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Player {
    pub pos: V2,
    pub vel: V2,
    /// Frames until the next dash is allowed.
    pub dash_cd: u8,
    /// Frames left in the current dash.
    pub dash_t: u8,
    pub kick_cd: u8,
    /// Frames left in which the swing can still connect.
    pub kick_t: u8,
    /// Last frame's buttons, to tell a fresh press from a held one.
    pub held: Buttons,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Ball {
    pub pos: V2,
    pub vel: V2,
}

/// `t` counts down to the next kick-off.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Play,
    Goal { by: u8, t: u8 },
    Over { winner: u8, t: u8 },
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Puck {
    pub players: [Player; 2],
    pub ball: Ball,
    pub score: [u8; 2],
    pub phase: Phase,
    pub frame: u32,
}

impl Puck {
    pub fn new() -> Puck {
        Puck {
            players: [Player::at_start(0), Player::at_start(1)],
            ball: Ball {
                pos: centre(),
                vel: V2::ZERO,
            },
            score: [0, 0],
            phase: Phase::Play,
            frame: 0,
        }
    }

    fn kick_off(&mut self, ball_shift: i32) {
        for (i, p) in self.players.iter_mut().enumerate() {
            *p = Player {
                held: p.held,
                ..Player::at_start(i)
            };
        }
        self.ball = Ball {
            pos: centre() + V2::new(Fx::from_int(ball_shift), Fx::ZERO),
            vel: V2::ZERO,
        };
        self.phase = Phase::Play;
    }

    fn tick_phase(&mut self) {
        match &mut self.phase {
            Phase::Play => {}
            Phase::Goal { t, .. } | Phase::Over { t, .. } if *t > 1 => *t -= 1,
            Phase::Goal { by, .. } => {
                let towards_conceder = if *by == 0 { 1 } else { -1 };
                self.kick_off(KICKOFF_SHIFT * towards_conceder);
            }
            Phase::Over { .. } => {
                self.score = [0, 0];
                self.kick_off(0);
            }
        }
    }

    /// Both swings are worked out from the same puck and added, so neither
    /// player gets priority when they connect on the same frame.
    fn apply_kicks(&mut self, dirs: [V2; 2]) {
        let mut launch = None;
        for (i, p) in self.players.iter_mut().enumerate() {
            let gap = self.ball.pos - p.pos;
            if p.kick_t == 0 || gap.len() > KICK_REACH {
                continue;
            }
            p.kick_t = 0;
            let away = unit_or(gap, forward(i));
            let aim = unit_or(away + scale(dirs[i], KICK_STEER), away);
            let shot = scale(aim, KICK_SPEED) + scale(p.vel, KICK_CARRY);
            launch = Some(launch.unwrap_or(V2::ZERO) + shot);
        }
        if let Some(vel) = launch {
            self.ball.vel = capped(vel, BALL_MAX);
        }
    }

    fn step(&mut self) {
        for p in &mut self.players {
            p.pos += scale(p.vel, STEP);
        }
        self.ball.pos += scale(self.ball.vel, STEP);

        self.collide_players();
        self.collide_ball();
        self.ball.hit_walls();
        self.make_room_for_ball();
        for p in &mut self.players {
            p.hit_walls();
        }
    }

    fn collide_players(&mut self) {
        let [a, b] = &mut self.players;
        let gap = b.pos - a.pos;
        let overlap = Fx::from_int(2 * PLAYER_R) - gap.len();
        if overlap <= Fx::ZERO {
            return;
        }
        let n = unit_or(gap, forward(0));
        let push = scale(n, overlap * HALF);
        a.pos -= push;
        b.pos += push;

        let closing = (a.vel - b.vel).dot(n);
        if closing > Fx::ZERO {
            let change = scale(n, closing * BODY_HIT * HALF);
            a.vel = capped(a.vel - change, PLAYER_MAX);
            b.vel = capped(b.vel + change, PLAYER_MAX);
        }
    }

    /// Like the kicks, both contacts read the same puck before either moves it.
    fn collide_ball(&mut self) {
        let before = self.ball;
        for (i, p) in self.players.iter_mut().enumerate() {
            let gap = before.pos - p.pos;
            let overlap = Fx::from_int(PLAYER_R + BALL_R) - gap.len();
            if overlap <= Fx::ZERO {
                continue;
            }
            let n = unit_or(gap, forward(i));
            self.ball.pos += scale(n, overlap);

            let closing = (p.vel - before.vel).dot(n);
            if closing > Fx::ZERO {
                let change = closing * BALL_HIT;
                self.ball.vel += scale(n, change * BALL_SHARE);
                p.vel = capped(p.vel - scale(n, change * PLAYER_SHARE), PLAYER_MAX);
            }
        }
        self.ball.vel = capped(self.ball.vel, BALL_MAX);
    }

    /// A puck squeezed against a wall or the other player has nowhere to go,
    /// so whatever overlap is left moves the players instead.
    fn make_room_for_ball(&mut self) {
        for (i, p) in self.players.iter_mut().enumerate() {
            let gap = p.pos - self.ball.pos;
            let overlap = Fx::from_int(PLAYER_R + BALL_R) - gap.len();
            if overlap > Fx::ZERO {
                p.pos += scale(unit_or(gap, -forward(i)), overlap);
            }
        }
    }

    fn check_goal(&mut self) {
        let by = if self.ball.pos.x < Fx::from_int(-BALL_R) {
            1
        } else if self.ball.pos.x > Fx::from_int(W + BALL_R) {
            0
        } else {
            return;
        };
        self.score[by] += 1;
        let by = by as u8;
        self.phase = if self.score[by as usize] >= WIN_SCORE {
            Phase::Over {
                winner: by,
                t: OVER_FRAMES,
            }
        } else {
            Phase::Goal { by, t: GOAL_FRAMES }
        };
    }
}

impl Default for Puck {
    fn default() -> Puck {
        Puck::new()
    }
}

impl Game for Puck {
    fn advance(&mut self, inputs: [Buttons; 2]) {
        self.frame = self.frame.wrapping_add(1);
        self.tick_phase();

        // Between goals the bodies coast to a stop and the controls are dead.
        let playing = self.phase == Phase::Play;
        let mut dirs = [V2::ZERO; 2];
        for (i, p) in self.players.iter_mut().enumerate() {
            let pressed = inputs[i] & !p.held;
            p.held = inputs[i];
            if playing {
                dirs[i] = direction(inputs[i]);
                p.control(dirs[i], pressed, forward(i));
            } else {
                p.control(V2::ZERO, 0, forward(i));
            }
        }
        if playing {
            self.apply_kicks(dirs);
        }
        self.ball.glide();
        for _ in 0..STEPS {
            self.step();
        }
        if playing {
            self.check_goal();
        }
    }

    fn checksum(&self) -> u32 {
        // Taking the structs apart by name makes the compiler complain if a
        // field is ever added and not hashed.
        let Puck {
            players,
            ball,
            score,
            phase,
            frame,
        } = self;
        let mut h = Fnv::new();
        for p in players {
            let Player {
                pos,
                vel,
                dash_cd,
                dash_t,
                kick_cd,
                kick_t,
                held,
            } = *p;
            h.vector(pos);
            h.vector(vel);
            h.word(u32::from_le_bytes([dash_cd, dash_t, kick_cd, kick_t]));
            h.word(held as u32);
        }
        let Ball { pos, vel } = *ball;
        h.vector(pos);
        h.vector(vel);
        let phase = match *phase {
            Phase::Play => [0, 0, 0],
            Phase::Goal { by, t } => [1, by, t],
            Phase::Over { winner, t } => [2, winner, t],
        };
        h.word(u32::from_le_bytes([score[0], score[1], 0, 0]));
        h.word(u32::from_le_bytes([phase[0], phase[1], phase[2], 0]));
        h.word(*frame);
        h.0
    }
}

impl Player {
    fn at_start(side: usize) -> Player {
        let x = if side == 0 { W / 4 } else { W - W / 4 };
        Player {
            pos: V2::new(Fx::from_int(x), Fx::from_int(H / 2)),
            vel: V2::ZERO,
            dash_cd: 0,
            dash_t: 0,
            kick_cd: 0,
            kick_t: 0,
            held: 0,
        }
    }

    fn control(&mut self, dir: V2, pressed: Buttons, forward: V2) {
        for timer in [
            &mut self.dash_cd,
            &mut self.dash_t,
            &mut self.kick_cd,
            &mut self.kick_t,
        ] {
            *timer = timer.saturating_sub(1);
        }

        if pressed & btn::DASH != 0 && self.dash_cd == 0 {
            let heading = if dir == V2::ZERO {
                unit_or(self.vel, forward)
            } else {
                dir
            };
            self.vel = scale(heading, DASH_SPEED);
            self.dash_t = DASH_FRAMES;
            self.dash_cd = DASH_COOLDOWN;
        }
        if pressed & btn::KICK != 0 && self.kick_cd == 0 {
            self.kick_t = KICK_FRAMES;
            self.kick_cd = KICK_COOLDOWN;
        }

        // A dash flies straight. Steering and drag come back when it ends.
        if self.dash_t == 0 {
            self.vel = scale(self.vel + scale(dir, ACCEL), PLAYER_DRAG);
        }
    }

    fn hit_walls(&mut self) {
        let lo = Fx::from_int(PLAYER_R);
        let hi = |size| Fx::from_int(size - PLAYER_R);
        let Player { pos, vel, .. } = self;
        bounce(&mut pos.x, &mut vel.x, lo, hi(W), PLAYER_WALL_BOUNCE);
        bounce(&mut pos.y, &mut vel.y, lo, hi(H), PLAYER_WALL_BOUNCE);

        let (inward, depth) = corner(self.pos);
        if depth > Fx::ZERO {
            let n = scale(inward, DIAGONAL);
            self.pos += scale(inward, depth * HALF);
            let into = self.vel.dot(n);
            if into < Fx::ZERO {
                self.vel -= scale(n, into);
            }
        }
    }
}

impl Ball {
    fn glide(&mut self) {
        self.vel = scale(self.vel, BALL_DRAG);
        let (inward, depth) = corner(self.pos);
        if self.in_mouth() {
            // A puck resting on the line rolls in rather than stalling the match.
            let left = self.pos.x < Fx::from_int(BALL_R);
            self.vel.x += if left { -NET_SLOPE } else { NET_SLOPE };
        } else if depth > Fx::ZERO {
            self.vel += V2::new(inward.x * CORNER_SLOPE.x, inward.y * CORNER_SLOPE.y);
        }
        self.vel = capped(self.vel, BALL_MAX);
    }

    /// Whether the puck is between the posts and at least touching the goal
    /// line. Clipping a post counts as in when that is the shorter way out.
    fn in_mouth(&self) -> bool {
        let r = Fx::from_int(BALL_R);
        let V2 { x, y } = self.pos;
        let past_line = (r - x).max(x - Fx::from_int(W) + r);
        let past_post = (Fx::from_int(GOAL_TOP) + r - y).max(y - Fx::from_int(GOAL_BOTTOM) + r);
        past_line > past_post.max(Fx::ZERO)
    }

    fn hit_walls(&mut self) {
        let (left, right, top, bottom, keep) = if self.in_mouth() {
            (
                -GOAL_DEPTH,
                W + GOAL_DEPTH,
                GOAL_TOP,
                GOAL_BOTTOM,
                NET_BOUNCE,
            )
        } else {
            (0, W, 0, H, WALL_BOUNCE)
        };
        let lo = |edge| Fx::from_int(edge + BALL_R);
        let hi = |edge| Fx::from_int(edge - BALL_R);
        let Ball { pos, vel } = self;
        bounce(&mut pos.x, &mut vel.x, lo(left), hi(right), keep);
        bounce(&mut pos.y, &mut vel.y, lo(top), hi(bottom), keep);
    }
}

/// Keeps `pos` in `lo..=hi`, reflecting any velocity that points outwards.
fn bounce(pos: &mut Fx, vel: &mut Fx, lo: Fx, hi: Fx, keep: Fx) {
    if *pos < lo {
        *pos = lo;
        *vel = vel.abs() * keep;
    } else if *pos > hi {
        *pos = hi;
        *vel = -(vel.abs() * keep);
    }
}

/// The signs pointing from the nearest corner back to the rink, and how deep
/// inside the kept-clear corner `pos` is (negative when outside it).
fn corner(pos: V2) -> (V2, Fx) {
    let (w, h) = (Fx::from_int(W), Fx::from_int(H));
    let (sx, dx) = if pos.x < w - pos.x {
        (Fx::ONE, pos.x)
    } else {
        (-Fx::ONE, w - pos.x)
    };
    let (sy, dy) = if pos.y < h - pos.y {
        (Fx::ONE, pos.y)
    } else {
        (-Fx::ONE, h - pos.y)
    };
    (V2::new(sx, sy), Fx::from_int(CORNER) - dx - dy)
}

fn direction(buttons: Buttons) -> V2 {
    let axis = |neg, pos| match (buttons & neg != 0, buttons & pos != 0) {
        (true, false) => -Fx::ONE,
        (false, true) => Fx::ONE,
        _ => Fx::ZERO,
    };
    let dir = V2::new(axis(btn::LEFT, btn::RIGHT), axis(btn::UP, btn::DOWN));
    if dir.x != Fx::ZERO && dir.y != Fx::ZERO {
        scale(dir, DIAGONAL)
    } else {
        dir
    }
}

/// The way a player attacks.
fn forward(side: usize) -> V2 {
    let x = if side == 0 { Fx::ONE } else { -Fx::ONE };
    V2::new(x, Fx::ZERO)
}

fn centre() -> V2 {
    V2::new(Fx::from_int(W / 2), Fx::from_int(H / 2))
}

fn unit_or(v: V2, fallback: V2) -> V2 {
    if v == V2::ZERO {
        fallback
    } else {
        v.normalized()
    }
}

/// `Fx` multiplication rounds towards minus infinity, which would give the
/// player moving left a sliver more speed than the one moving right. Vectors
/// here are scaled by magnitude instead, so both directions round alike.
fn scale(v: V2, k: Fx) -> V2 {
    let part = |c: Fx| if c < Fx::ZERO { -(-c * k) } else { c * k };
    V2::new(part(v.x), part(v.y))
}

fn capped(v: V2, max: Fx) -> V2 {
    if v.len() > max {
        scale(v.normalized(), max)
    } else {
        v
    }
}

struct Fnv(u32);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0x811c_9dc5)
    }

    fn word(&mut self, word: u32) {
        for byte in word.to_le_bytes() {
            self.0 = (self.0 ^ byte as u32).wrapping_mul(0x0100_0193);
        }
    }

    fn vector(&mut self, v: V2) {
        self.word(v.x.raw() as u32);
        self.word(v.y.raw() as u32);
    }
}
