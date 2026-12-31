# Design notes

## The problem

Two players, two machines, and up to a few hundred milliseconds between them.
Both must end up with exactly the same match, and neither should feel the
distance.

Sending positions around is one answer, but then the machines disagree and
something has to pick a winner. Mirage sends only button presses. If both sides
start from the same state and apply the same inputs in the same order, they get
the same match, and a packet stays tiny however complex the game is.

The catch is that frame 100 needs the other player's input for frame 100, which
hasn't arrived yet. Lockstep waits for it. Rollback guesses.

## One step of a session

`Session::tick` in `crates/mirage/src/session.rs` does this 60 times a second:

1. If we are already 16 frames past the newest real input, stop and wait.
2. If a real input showed that an old guess was wrong, load the state from
   before that frame and replay up to the present.
3. Run the new frame, guessing the other player's input if needed.
4. Checksum every state that can no longer change.

Lockstep is the same code with the prediction limit set to zero. That keeps the
comparison in the demo honest: the only difference between the rinks is the
setting.

## Packets

Packets go over an unreliable, unordered channel. A reliable one would hold back
new inputs while it resends old ones, which is the worst thing to do here.

Every packet carries all inputs the other side hasn't acknowledged, stored as
runs because buttons are held for many frames. When a packet is lost, the next
one contains everything it did. A 16 bit checksum rejects damaged packets, and
the decoder is tested against random bytes.

## Staying deterministic

Floating point can round differently between builds and machines, and one bit is
enough to split a match. The game uses Q16.16 fixed point throughout, with
wrapping arithmetic so that debug and release builds agree too.

Each packet includes the checksum of the newest confirmed state. If the two sides
ever disagree, both find out within a few frames. In CI, eight bot matches of
20,000 frames are played natively and in WebAssembly, and must end in the same
state.

## Keeping the clocks level

If one machine runs slightly ahead, that player gets all the rollbacks and the
other gets none. Each side estimates how far ahead it is and sends that number
along. Half the difference between the two estimates is the real gap, because
errors from an uneven route cancel out. The side in front slows down by up to 5%
until it is level.

The first benchmarks showed 60.6 frames a second where there should have been 60.
One side measured its lead before running a frame and reported it after, so both
always thought they were half a frame behind and sped up. Both numbers are now
taken at the same moment.

## The idea that didn't work

The standard guess is that the other player keeps pressing whatever they pressed
last. That is always wrong at the end of a tap, so I tried a second predictor,
`Habit`, which learns how long the opponent tends to hold each button and
releases it when a release becomes likely.

Against bots at 200 ms ping it made slightly fewer wrong guesses:

| Predictor | Wrong guesses | Rollbacks per second | Opponent's average jump |
| --- | ---: | ---: | ---: |
| Repeat last | 9.38% | 4.56 | 17.8 units |
| Habit | 9.11% | 4.50 | 18.8 units |

The rollbacks that were left moved things further, and total movement on screen
went up by 4%. Fewer wrong guesses isn't the goal, a steadier picture is, so
repeating the last input stays the default. `Habit` is still there behind a
setting. Bots change direction almost at random, so real players could give a
different result, and I haven't measured that.

## Limits

- Two players only.
- No relay server, so some strict networks can't connect.
- It has been tested between two pages on one machine with added lag, and on the
  simulated network. It hasn't been measured between two homes yet.
- In a direct match each player can see the other's inputs a moment early, and a
  modified client could use that. Rollback protects against drifting apart, not
  against cheating.
