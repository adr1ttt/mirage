import '@fontsource-variable/archivo/wdth.css';
import './style.css';
import { startDuel } from './duel';
import { mountExplainer } from './explain';
import { mountOnline } from './online';
import { mountResults } from './results';
import init from './wasm/mirage_wasm';

const byId = (id: string) => document.getElementById(id)!;

mountExplainer(byId('explain'));
mountResults(byId('results'));

try {
  await init();
  startDuel(byId('duel'));
  mountOnline(byId('online'));
} catch (error) {
  console.error(error);
  byId('hint-text').textContent = 'The match could not start. Mirage needs a browser with WebAssembly.';
}
