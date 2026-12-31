use std::collections::VecDeque;

use mirage::fixed::Fx;
use mirage::rng::Rng;
use mirage::Buttons;

use crate::{btn, Ball, Phase, Puck, BALL_R, GOAL_BOTTOM, GOAL_TOP, H, PLAYER_R, W};

const CONTACT: i32 = PLAYER_R + BALL_R;
/// Distance at which the bot thinks a kick will connect.
const KICK_RANGE: i32 = CONTACT + 12;

/// Plays at the level of a decent human: it sees the match late, commits to a
/// direction for a while, and sometimes gets it wrong.
#[derive(Clone, Debug)]
pub struct Bot {
    side: usize,
    rng: Rng,
    /// What the bot has yet to notice, oldest first.
    unseen: VecDeque<Puck>,
    reaction: usize,
    /// Direction as signs, in the bot's own frame where +x is attack.
    dir: (i32, i32),
    rethink_in: u32,
    dash_hold: u32,
    kick_hold: u32,
    aim_y: i32,
}

/// The rink as this bot sees it, in whole units, turned so it attacks right.
struct Scene {
    me: (i32, i32),
    rival: (i32, i32),
    ball: (i32, i32),
    /// Puck velocity in tenths of a unit per frame.
    drift: (i32, i32),
}

impl Bot {
    pub fn new(seed: u64, side: usize) -> Bot {
        let mut rng = Rng::new(seed ^ ((side as u64 + 1) << 56));
        let reaction = 10 + rng.below(5) as usize;
        Bot {
            side,
            rng,
            unseen: VecDeque::with_capacity(reaction + 1),
            reaction,
            dir: (0, 0),
            rethink_in: 0,
            dash_hold: 0,
            kick_hold: 0,
            aim_y: H / 2,
        }
    }

    /// Call once per frame with the state on this bot's screen.
    pub fn think(&mut self, view: &Puck) -> Buttons {
        self.unseen.push_back(view.clone());
        if self.unseen.len() <= self.reaction {
            return 0;
        }
        let Some(seen) = self.unseen.pop_front() else {
            return 0;
        };
        self.rethink_in = self.rethink_in.saturating_sub(1);
        self.dash_hold = self.dash_hold.saturating_sub(1);
        self.kick_hold = self.kick_hold.saturating_sub(1);

        if seen.phase != Phase::Play {
            self.dir = (0, 0);
            return self.buttons();
        }

        let scene = self.scene(view, &seen);
        if self.rethink_in == 0 {
            self.rethink(&scene, view.players[self.side].dash_cd == 0);
        }
        let can_kick = view.players[self.side].kick_cd == 0;
        if can_kick && self.kick_hold == 0 && self.wants_kick(&scene) && self.rng.chance(0.3) {
            self.kick_hold = self.tap();
        }
        self.buttons()
    }

    /// People know where their own hands put them, so the bot's own position is
    /// current. Everything else is old news carried forward by a guess.
    fn scene(&self, now: &Puck, seen: &Puck) -> Scene {
        let late = self.reaction as i32;
        let me = &now.players[self.side];
        let rival = &seen.players[1 - self.side];
        let Ball { pos, vel } = seen.ball;
        let ahead = |p: Fx, v: Fx| floor(p) + tenths(v) * late / 10;

        let flip = |x: i32| if self.side == 0 { x } else { W - x };
        let sign = if self.side == 0 { 1 } else { -1 };
        Scene {
            me: (flip(floor(me.pos.x)), floor(me.pos.y)),
            rival: (flip(floor(rival.pos.x)), floor(rival.pos.y)),
            ball: (flip(ahead(pos.x, vel.x)), ahead(pos.y, vel.y)),
            drift: (sign * tenths(vel.x), tenths(vel.y)),
        }
    }

    fn rethink(&mut self, scene: &Scene, can_dash: bool) {
        self.rethink_in = 5 + self.rng.below(6);
        if self.rng.chance(0.15) {
            let spread = (GOAL_BOTTOM - GOAL_TOP - 4 * BALL_R) as u32;
            self.aim_y = GOAL_TOP + 2 * BALL_R + self.rng.below(spread) as i32;
        }
        if self.rng.chance(0.06) {
            // A lapse: keep doing the old thing for longer than makes sense.
            self.rethink_in += 8;
            return;
        }

        let slip = self.rng.below(25) as i32 - 12;
        let (tx, ty) = self.target(scene);
        let (dx, dy) = (tx - scene.me.0, ty + slip - scene.me.1);
        self.dir = eight_way(dx, dy);

        let far = distance(dx, dy) > 150;
        let beaten = scene.ball.0 < scene.me.0;
        let chance = if beaten { 0.5 } else { 0.18 };
        // Dashing back through the puck would send it into the bot's own net.
        let risky = beaten && (scene.ball.1 - scene.me.1).abs() < 2 * CONTACT;
        if can_dash && self.dash_hold == 0 && far && !risky && self.rng.chance(chance) {
            self.dash_hold = self.tap();
        }
    }

    fn target(&self, scene: &Scene) -> (i32, i32) {
        let me = scene.me;
        let reach = distance(scene.ball.0 - me.0, scene.ball.1 - me.1);
        let lead = (reach / 8).min(35);
        let ball = (
            (scene.ball.0 + scene.drift.0 * lead / 10).clamp(BALL_R, W - BALL_R),
            fold(scene.ball.1 + scene.drift.1 * lead / 10),
        );

        if ball.0 < 80 && !(GOAL_TOP..=GOAL_BOTTOM).contains(&ball.1) {
            // No room behind it here, so scoop it along the wall away from goal.
            let goal_side = if ball.1 < H / 2 { 1 } else { -1 };
            return (PLAYER_R, ball.1 + goal_side * (CONTACT - 12));
        }
        if ball.0 < me.0 + BALL_R {
            // Wrong side of the puck: get goal-side without knocking it home.
            let in_the_way = (ball.1 - me.1).abs() < CONTACT + 20 && me.0 - ball.0 < 170;
            let y = if in_the_way {
                let detour = CONTACT + 30;
                let above = me.1 < ball.1 && ball.1 > detour || ball.1 > H - detour;
                ball.1 + if above { -detour } else { detour }
            } else {
                (ball.1 * 2 + H / 2) / 3
            };
            return (ball.0 - 80, y);
        }

        let rival_reach = distance(ball.0 - scene.rival.0, ball.1 - scene.rival.1);
        if ball.0 > W * 3 / 5 && rival_reach + 120 < distance(ball.0 - me.0, ball.1 - me.1) {
            // The rival gets there first, so cover the shot instead.
            return (W * 2 / 5, (ball.1 + H / 2) / 2);
        }

        // Line up on the far side of the puck from the goal, then drive through.
        let shot = (W - ball.0, self.aim_y - ball.1);
        let len = distance(shot.0, shot.1).max(1);
        let behind = (
            ball.0 - shot.0 * (CONTACT + 8) / len,
            ball.1 - shot.1 * (CONTACT + 8) / len,
        );
        if distance(behind.0 - me.0, behind.1 - me.1) < 26 {
            (me.0 + shot.0, me.1 + shot.1)
        } else {
            behind
        }
    }

    fn wants_kick(&self, scene: &Scene) -> bool {
        let (dx, dy) = (scene.ball.0 - scene.me.0, scene.ball.1 - scene.me.1);
        let clear_of_own_goal = dx > 6 || scene.ball.0 < 80 && dx > -6;
        clear_of_own_goal && distance(dx, dy) < KICK_RANGE
    }

    fn tap(&mut self) -> u32 {
        4 + self.rng.below(4)
    }

    fn buttons(&self) -> Buttons {
        let (x, y) = self.dir;
        let x = if self.side == 0 { x } else { -x };
        let mut out = 0;
        for (on, button) in [
            (x < 0, btn::LEFT),
            (x > 0, btn::RIGHT),
            (y < 0, btn::UP),
            (y > 0, btn::DOWN),
            (self.dash_hold > 0, btn::DASH),
            (self.kick_hold > 0, btn::KICK),
        ] {
            if on {
                out |= button;
            }
        }
        out
    }
}

fn floor(v: Fx) -> i32 {
    v.raw() >> 16
}

fn tenths(v: Fx) -> i32 {
    floor(v * Fx::from_int(10))
}

fn distance(dx: i32, dy: i32) -> i32 {
    (dx * dx + dy * dy).isqrt()
}

/// Reflects a predicted height off the top and bottom walls.
fn fold(y: i32) -> i32 {
    let (lo, hi) = (BALL_R, H - BALL_R);
    let y = if y < lo { 2 * lo - y } else { y };
    let y = if y > hi { 2 * hi - y } else { y };
    y.clamp(lo, hi)
}

/// Closest of the eight stick directions, or neutral when already there.
fn eight_way(dx: i32, dy: i32) -> (i32, i32) {
    if distance(dx, dy) < 10 {
        return (0, 0);
    }
    // tan(22.5 degrees) is about 2/5.
    let x = if dx.abs() * 5 > dy.abs() * 2 {
        dx.signum()
    } else {
        0
    };
    let y = if dy.abs() * 5 > dx.abs() * 2 {
        dy.signum()
    } else {
        0
    };
    (x, y)
}
