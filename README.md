# Mirage

Rollback netcode in Rust, with a demo you can play in the browser.

![The same match over a 160 ms connection, without Mirage on the left and with it on the right](docs/demo.gif)

Both rinks above get the same button presses and the same bad connection. On the
left, the game waits for the other player's input before it moves. On the right,
Mirage guesses that input, moves at once, and quietly rewrites the last few
frames when a guess turns out wrong.

## Results

From `cargo run --release -p lab`: 40 matches of two virtual minutes per row,
bots on both sides, on a simulated network. The version without rollback has its
input delay tuned to each network, so this is a fair fight.

| Network | Ping, jitter, loss | Input lag without | Input lag with | Frozen frames without | Frozen frames with |
| --- | --- | ---: | ---: | ---: | ---: |
| Home Wi-Fi | 45 ms, 8 ms, 1% | 66.7 ms | 16.7 ms | 0.04% | 0.00% |
| Mobile 4G | 90 ms, 20 ms, 3% | 117.9 ms | 16.7 ms | 0.92% | 0.01% |
| Across the world | 200 ms, 15 ms, 1% | 150.1 ms | 16.7 ms | 0.12% | 0.00% |
| Terrible | 250 ms, 50 ms, 12% | 254.3 ms | 16.9 ms | 1.60% | 0.52% |

- No desyncs in any of those matches.
- Rewinding and replaying 16 frames takes about 6 µs, out of 16,667 µs in a frame.
- Each player sends about 1.4 KB/s, before UDP and WebRTC headers.

Rollback isn't free. At 200 ms ping it corrects the picture about 4.6 times a
second, by 18 units on average for the opponent on a 960 unit wide rink. The
renderer blends those jumps out over a tenth of a second.

## Run it

You need Rust, Node 22 and [wasm-pack](https://rustwasm.github.io/wasm-pack/).

```sh
rustup target add wasm32-unknown-unknown
cd site
npm install
npm run wasm
npm run dev
```

Move with WASD or the arrow keys, dash with Space, kick with J or Shift.

"Play a friend" connects two browsers directly over WebRTC. There is no game
server: you send a link, your friend sends back a code. Some strict networks
block direct connections, and there is no relay to fall back on.

```sh
cargo test --release            # engine, game and network tests
cargo run --release -p lab      # the measurements above
```

## How it is put together

| | |
| --- | --- |
| `crates/mirage` | The engine: prediction, rollback, clock sync, packets, desync checks. No dependencies. |
| `crates/puck` | The game, in fixed point arithmetic, and a bot that plays it. |
| `crates/lab` | A simulated network (delay, jitter, bursty loss) and the benchmarks. |
| `crates/wasm` | Browser bindings. |
| `site` | The page, in TypeScript with no framework. |

To use the engine with another game, implement one trait:

```rust
pub trait Game: Clone {
    fn advance(&mut self, inputs: [Buttons; 2]);
    fn checksum(&self) -> u32;
}
```

[docs/design.md](docs/design.md) explains the decisions, including one idea that
didn't work.
