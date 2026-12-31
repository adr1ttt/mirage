//! A bad internet connection in a box: two peers playing over simulated links on
//! a virtual clock, so hours of lag can be replayed from a seed in seconds.

mod duel;
mod net;

pub use duel::{lockstep_delay, Cell, Duel, Mode};
pub use net::{Link, Net};
