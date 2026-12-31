//! JavaScript bindings: the side by side demo and the two player match.

mod demo;
mod online;
mod view;

pub use demo::Demo;
pub use online::Online;

use mirage::Game;
use wasm_bindgen::prelude::wasm_bindgen;

/// Plays a bot match and returns the final checksum. The native test and
/// `site/e2e/determinism.mjs` both run it, which proves that a browser and a
/// native build compute the same match bit for bit.
#[wasm_bindgen]
pub fn fingerprint(seed: u32, frames: u32) -> u32 {
    let mut game = puck::Puck::new();
    let mut bots = [0, 1].map(|side| puck::Bot::new(seed.into(), side));
    for _ in 0..frames {
        let inputs = [bots[0].think(&game), bots[1].think(&game)];
        game.advance(inputs);
    }
    game.checksum()
}

#[cfg(test)]
mod tests {
    #[test]
    fn fingerprints_match_the_ones_the_browser_build_is_checked_against() {
        let expected = include_str!("../fingerprints.json");
        let got: Vec<String> = (1..=8)
            .map(|seed| super::fingerprint(seed, 20_000).to_string())
            .collect();
        assert_eq!(format!("[{}]\n", got.join(", ")), expected);
    }
}
