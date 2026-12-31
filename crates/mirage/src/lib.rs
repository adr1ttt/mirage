//! Rollback netcode for two players.
//!
//! Each peer simulates every frame immediately, guessing what the other player
//! is pressing. When the real input arrives and the guess was wrong, the session
//! rewinds to that frame and replays up to the present.

pub mod fixed;
mod predict;
pub mod rng;
mod session;
mod wire;

pub use predict::Predictor;
pub use session::{Config, Rollback, Session, Stats, Tick};

/// Length of one simulation step in microseconds (60 Hz).
pub const FRAME_US: u64 = 16_667;

/// One bit per button.
pub type Buttons = u16;

pub trait Game: Clone {
    /// Advances exactly one frame. The same state and inputs must give the same
    /// result on every machine.
    fn advance(&mut self, inputs: [Buttons; 2]);

    fn checksum(&self) -> u32;
}
