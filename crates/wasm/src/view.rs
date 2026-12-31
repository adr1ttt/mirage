//! Flattens matches into the float arrays the page reads.

use mirage::fixed::V2;
use puck::{Phase, Player, Puck};

/// Lays a match out as 26 floats. `site/src/view.ts` names the same offsets.
pub fn write_view(p: &Puck) -> Vec<f32> {
    let mut out = Vec::with_capacity(26);
    for player in &p.players {
        push(&mut out, player.pos);
        push(&mut out, player.vel);
        out.extend([player.dash_t, player.kick_t].map(f32::from));
    }
    push(&mut out, p.ball.pos);
    push(&mut out, p.ball.vel);
    out.extend(p.score.map(f32::from));
    let (phase, arg, t) = match p.phase {
        Phase::Play => (0, 0, 0),
        Phase::Goal { by, t } => (1, by, t),
        Phase::Over { winner, t } => (2, winner, t),
    };
    out.extend([phase, arg, t].map(f32::from));
    out.push(p.frame as f32);
    let cooldowns = |p: &Player| [p.dash_cd, p.kick_cd].map(f32::from);
    out.extend(p.players.iter().flat_map(cooldowns));
    out
}

/// How far a rollback moved things: the wrong guess minus the corrected state,
/// as `[p1, ball, p0]` x and y pairs.
pub fn correction(before: &Puck, after: &Puck) -> [f32; 6] {
    let p1 = before.players[1].pos - after.players[1].pos;
    let ball = before.ball.pos - after.ball.pos;
    let p0 = before.players[0].pos - after.players[0].pos;
    [p1.x, p1.y, ball.x, ball.y, p0.x, p0.y].map(|v| v.to_f32())
}

fn push(out: &mut Vec<f32>, v: V2) {
    out.extend([v.x.to_f32(), v.y.to_f32()]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mirage::fixed::Fx;

    fn v(x: i32, y: i32) -> V2 {
        V2::new(Fx::from_int(x), Fx::from_int(y))
    }

    #[test]
    fn view_layout_matches_the_page() {
        let mut p = Puck::new();
        for (i, player) in p.players.iter_mut().enumerate() {
            let base = i as i32 * 10;
            player.pos = v(base + 1, base + 2);
            player.vel = v(base + 3, base + 4);
            player.dash_t = i as u8 * 10 + 5;
            player.kick_t = i as u8 * 10 + 6;
            player.dash_cd = i as u8 * 2 + 40;
            player.kick_cd = i as u8 * 2 + 41;
        }
        p.ball.pos = v(21, 22);
        p.ball.vel = v(23, -24);
        p.score = [3, 4];
        p.phase = Phase::Goal { by: 1, t: 30 };
        p.frame = 99;
        let expected = [
            1, 2, 3, 4, 5, 6, 11, 12, 13, 14, 15, 16, 21, 22, 23, -24, 3, 4, 1, 1, 30, 99, 40, 41,
            42, 43,
        ];
        assert_eq!(write_view(&p), expected.map(|n| n as f32));

        p.phase = Phase::Over { winner: 1, t: 7 };
        assert_eq!(write_view(&p)[18..21], [2.0, 1.0, 7.0]);
    }

    #[test]
    fn correction_points_from_the_new_state_to_the_old_one() {
        let after = Puck::new();
        let mut before = after.clone();
        before.players[1].pos.x += Fx::from_int(5);
        before.ball.pos.y -= Fx::from_int(3);
        assert_eq!(correction(&before, &after), [5.0, 0.0, 0.0, -3.0, 0.0, 0.0]);
    }
}
