//! Guessing the other player's next inputs.
//!
//! The usual guess is "whatever they pressed last". That is hard to beat for a
//! held direction but always wrong at the end of a tap. `Habit` keeps, for each
//! button, a record of how long it tends to stay down or up, and flips the
//! button once it has probably been released.
//!
//! Guesses never reach the confirmed state, so floats are fine here.

use crate::Buttons;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Predictor {
    /// Assume nothing changes.
    RepeatLast,
    /// Learn how long this opponent holds each button.
    Habit,
}

const BITS: usize = Buttons::BITS as usize;
/// Holds longer than this all count as "long".
const LONGEST: usize = 48;
/// Older holds fade once this many have been seen, so the guess follows the
/// player's current habits.
const MEMORY: f32 = 48.0;
/// Imaginary holds that never ended. Keeps one odd tap from changing the guess.
const DOUBT: f32 = 3.0;

#[derive(Clone)]
struct Holds {
    reached: [f32; LONGEST],
    ended: [f32; LONGEST],
}

impl Holds {
    const EMPTY: Holds = Holds {
        reached: [0.0; LONGEST],
        ended: [0.0; LONGEST],
    };

    fn record(&mut self, length: usize) {
        if self.reached[0] >= MEMORY {
            for n in self.reached.iter_mut().chain(&mut self.ended) {
                *n *= 0.5;
            }
        }
        let last = length.min(LONGEST) - 1;
        for n in &mut self.reached[..=last] {
            *n += 1.0;
        }
        if length <= LONGEST {
            self.ended[last] += 1.0;
        }
    }

    /// Chance that a hold which has lasted `length` frames lasts one more.
    fn survives(&self, length: usize) -> f32 {
        if length > LONGEST {
            return 1.0;
        }
        1.0 - self.ended[length - 1] / (self.reached[length - 1] + DOUBT)
    }
}

pub struct Guesser {
    kind: Predictor,
    last: Buttons,
    held: [usize; BITS],
    holds: Vec<[Holds; 2]>,
    path: Vec<Buttons>,
}

impl Guesser {
    /// `reach` is how many frames ahead guesses are needed.
    pub fn new(kind: Predictor, reach: usize) -> Guesser {
        Guesser {
            kind,
            last: 0,
            held: [LONGEST + 1; BITS],
            holds: vec![[Holds::EMPTY; 2]; BITS],
            path: vec![0; reach],
        }
    }

    pub fn observe(&mut self, input: Buttons) {
        if self.kind == Predictor::Habit {
            for bit in 0..BITS {
                let was = (self.last >> bit & 1) as usize;
                if (input >> bit & 1) as usize == was {
                    self.held[bit] = (self.held[bit] + 1).min(LONGEST + 1);
                } else {
                    self.holds[bit][was].record(self.held[bit]);
                    self.held[bit] = 1;
                }
            }
        }
        self.last = input;
    }

    /// Works out the guesses again. Call after a batch of `observe`.
    pub fn plan(&mut self) {
        self.path.fill(self.last);
        if self.kind == Predictor::RepeatLast {
            return;
        }
        for bit in 0..BITS {
            let mut on = (self.last >> bit & 1) as usize;
            let mut length = self.held[bit];
            let mut alive = 1.0;
            for guess in &mut self.path {
                alive *= self.holds[bit][on].survives(length);
                length += 1;
                if alive < 0.5 {
                    on ^= 1;
                    length = 1;
                    alive = 1.0;
                }
                *guess = *guess & !(1 << bit) | (on as Buttons) << bit;
            }
        }
    }

    /// The guess `ahead` frames after the newest real input (0 is the next one).
    pub fn guess(&self, ahead: usize) -> Buttons {
        self.path[ahead]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(g: &mut Guesser, input: Buttons, frames: usize) {
        for _ in 0..frames {
            g.observe(input);
        }
        g.plan();
    }

    #[test]
    fn habit_learns_when_a_tap_ends() {
        let mut g = Guesser::new(Predictor::Habit, 12);
        for gap in [31, 45, 38, 60, 52, 41, 35, 49] {
            feed(&mut g, 0b1, 5);
            feed(&mut g, 0, gap);
        }
        feed(&mut g, 0b1, 2);
        let path: Vec<_> = (0..6).map(|i| g.guess(i)).collect();
        assert_eq!(path, [1, 1, 1, 0, 0, 0]);
    }

    #[test]
    fn habit_repeats_until_it_has_evidence() {
        let mut g = Guesser::new(Predictor::Habit, 12);
        feed(&mut g, 0b1, 5);
        feed(&mut g, 0, 40);
        feed(&mut g, 0b1, 4);
        assert!((0..12).all(|i| g.guess(i) == 1));
    }
}
