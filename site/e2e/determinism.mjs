// Replays eight bot matches in WebAssembly and compares them with the native
// results in crates/wasm/fingerprints.json. Run after `npm run wasm`:
//   node e2e/determinism.mjs
import { readFileSync } from 'node:fs';
import { fingerprint, initSync } from '../src/wasm/mirage_wasm.js';

const file = (path) => readFileSync(new URL(path, import.meta.url));
initSync({ module: file('../src/wasm/mirage_wasm_bg.wasm') });

const expected = JSON.parse(file('../../crates/wasm/fingerprints.json'));
const got = expected.map((_, i) => fingerprint(i + 1, 20_000) >>> 0);
if (got.join() !== expected.join()) {
  console.error('wasm and native disagree', { expected, got });
  process.exit(1);
}
console.log(`${got.length} matches of 20,000 frames are identical in wasm and native`);
