//! Two players, one puck, two goals. The whole match is a small value that
//! advances one frame at a time using integers only, so it can be copied,
//! rewound and replayed to the same bits on any machine.

mod bot;
mod sim;

pub use bot::Bot;
pub use sim::{Ball, Phase, Player, Puck};

/// Field size. Player 0 starts on the left and attacks the right goal.
pub const W: i32 = 960;
pub const H: i32 = 540;
pub const PLAYER_R: i32 = 22;
pub const BALL_R: i32 = 12;
pub const GOAL_TOP: i32 = 180;
pub const GOAL_BOTTOM: i32 = 360;
/// How far past the goal line the puck can travel into the net.
pub const GOAL_DEPTH: i32 = 36;
/// Players are kept out of the corners: their centre stays at least this far
/// from a corner, measured as horizontal plus vertical distance. That leaves
/// the puck a gap to slip out through.
pub const CORNER: i32 = 120;
pub const WIN_SCORE: u8 = 5;

pub mod btn {
    use mirage::Buttons;

    pub const UP: Buttons = 1;
    pub const DOWN: Buttons = 2;
    pub const LEFT: Buttons = 4;
    pub const RIGHT: Buttons = 8;
    pub const DASH: Buttons = 16;
    pub const KICK: Buttons = 32;
}
