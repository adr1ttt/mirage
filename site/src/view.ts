/** Offsets into the Float32Array written by `crates/wasm/src/view.rs`. */
export const PLAYER = [0, 6] as const;
export const X = 0;
export const Y = 1;
export const VX = 2;
export const VY = 3;
export const DASH_T = 4;
export const KICK_T = 5;
export const BALL = 12;
export const SCORE = 16;
export const PHASE = 18;
export const PHASE_ARG = 19;
export const FRAME = 21;

/** Values of the phase slot. */
export const GOAL = 1;
export const OVER = 2;

/** Offsets into the array returned by `stats`. */
export const Stat = {
  inputLag: 0,
  fps: 1,
  rollbacks: 2,
  stalls: 5,
  predicted: 6,
  mispredicted: 7,
} as const;
