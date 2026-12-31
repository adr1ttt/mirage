import { claimFirstPress, peekButtons, playing, readButtons } from './input';
import { mountNetwork } from './network';
import { Arena } from './render';
import { drawStrip } from './strip';
import { Stat } from './view';
import { Demo } from './wasm/mirage_wasm';

const FIGURES_MS = 250;
/** Counts cover the last five seconds, so they follow the sliders. */
const WINDOW = 5000 / FIGURES_MS;
/** Stalls shorter than this are a hitch, longer ones deserve a word. */
const FROZEN_STEPS = 12;
const TAB_JANK_MS = 100;

const BOT_HINT = 'A bot is playing red in both rinks. Press <kbd>W</kbd><kbd>A</kbd><kbd>S</kbd><kbd>D</kbd> or the arrow keys to take over.';
const BOT_HINT_TOUCH = 'A bot is playing red in both rinks. Tap a rink to take over.';
const YOU_HINT =
  'You are red in both rinks. Move with <kbd>W</kbd><kbd>A</kbd><kbd>S</kbd><kbd>D</kbd> or arrows, dash with <kbd>Space</kbd>, kick with <kbd>J</kbd> or <kbd>Shift</kbd>.';
const YOU_HINT_TOUCH = 'You are red in both rinks. Get to the puck and kick it into the blue goal.';

/** One rink with its strip and figures. */
class Lane {
  private readonly arena: Arena;
  private readonly strip: HTMLCanvasElement;
  private readonly frozen: HTMLElement;
  private readonly figures = new Map<string, HTMLElement>();
  private readonly history: Float32Array[] = [];

  constructor(
    root: HTMLElement,
    private readonly demo: Demo,
    private readonly side: 0 | 1,
  ) {
    this.arena = new Arena(root.querySelector<HTMLCanvasElement>('.rink')!);
    this.strip = root.querySelector<HTMLCanvasElement>('.strip')!;
    this.frozen = root.querySelector<HTMLElement>('.frozen')!;
    for (const el of root.querySelectorAll<HTMLElement>('[data-figure]')) {
      this.figures.set(el.dataset.figure!, el);
    }
  }

  draw(ghosts: boolean, pressed: number): void {
    const { demo, side } = this;
    this.arena.draw(demo.view(side), {
      correction: demo.correction(side),
      ghost: ghosts ? demo.truth(side) : undefined,
      you: 0,
      pressed,
    });
    const cells = demo.strip(side);
    drawStrip(this.strip, cells);
    const newest = cells.subarray(-FROZEN_STEPS);
    this.frozen.hidden = newest.length < FROZEN_STEPS || newest.some((cell) => cell >= 0);
  }

  updateFigures(): void {
    const now = this.demo.stats(this.side);
    this.history.push(now);
    if (this.history.length > WINDOW + 1) this.history.shift();
    const start = this.history[0]!;
    const recent = (i: number) => now[i]! - start[i]!;

    const lag = Math.round(now[Stat.inputLag]!);
    const fps = Math.round(now[Stat.fps]!);
    this.show('lag', String(lag), lag > 100);
    this.show('fps', String(fps), fps < 55);
    this.show('stalls', String(recent(Stat.stalls)));
    this.show('rollbacks', String(recent(Stat.rollbacks)));
    const guesses = recent(Stat.predicted);
    const wrong = (100 * recent(Stat.mispredicted)) / guesses;
    this.show('wrong', guesses === 0 ? 'None made' : `${wrong.toFixed(1)}%`);
  }

  private show(figure: string, text: string, poor = false): void {
    const el = this.figures.get(figure)!;
    if (el.textContent !== text) el.textContent = text;
    el.classList.toggle('poor', poor);
  }
}

export function startDuel(root: HTMLElement): void {
  const demo = new Demo(Math.floor(Math.random() * 2 ** 32));
  const lanes = [...root.querySelectorAll<HTMLElement>('.lane')].map((el, i) => new Lane(el, demo, i === 0 ? 0 : 1));
  const rinks = root.querySelector<HTMLElement>('.lanes')!;
  const hint = root.querySelector<HTMLElement>('#hint-text')!;
  const take = root.querySelector<HTMLButtonElement>('#take')!;
  const pause = root.querySelector<HTMLButtonElement>('#pause')!;
  const ghosts = root.querySelector<HTMLInputElement>('#ghosts')!;
  const touchScreen = matchMedia('(pointer: coarse)');

  let you = false;
  let paused = false;
  let visible = false;
  let last = 0;
  let nextFigures = 0;

  mountNetwork(root.querySelector<HTMLElement>('#network')!, ({ ping, jitter, loss, burst }) =>
    demo.set_net(ping, jitter, loss / 100, burst / 100),
  );

  function setPlayer(human: boolean): void {
    you = human;
    if (human) {
      setPaused(false);
      // Claims the controls right away, before the next frame.
      readButtons();
    }
    const touch = touchScreen.matches;
    hint.innerHTML = human ? (touch ? YOU_HINT_TOUCH : YOU_HINT) : touch ? BOT_HINT_TOUCH : BOT_HINT;
    take.textContent = human ? 'Hand back to the bot' : 'Play red';
    take.classList.toggle('ghost', human);
    if (human && touch) root.scrollIntoView();
  }

  function setPaused(on: boolean): void {
    paused = on;
    pause.textContent = on ? 'Resume' : 'Pause';
  }

  const mayTakeOver = () => !you && visible && !playing();
  claimFirstPress(mayTakeOver);

  take.addEventListener('click', () => {
    setPlayer(!you);
    take.blur();
  });
  pause.addEventListener('click', () => setPaused(!paused));
  rinks.addEventListener('click', (e) => {
    if (e.target instanceof HTMLCanvasElement && !you) setPlayer(true);
  });
  addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && you && visible) setPlayer(false);
  });
  new IntersectionObserver(([entry]) => (visible = entry!.isIntersecting), { threshold: 0.2 }).observe(rinks);

  function frame(now: number): void {
    requestAnimationFrame(frame);
    const dt = Math.min(now - last, TAB_JANK_MS);
    last = now;
    if (!visible) return;
    if (mayTakeOver() && peekButtons() !== 0) setPlayer(true);
    if (paused) return;

    const buttons = you ? readButtons() : 0;
    demo.advance(Math.round(dt * 1000), you ? buttons : -1);
    for (const lane of lanes) lane.draw(ghosts.checked, buttons);
    if (now >= nextFigures) {
      nextFigures = now + FIGURES_MS;
      for (const lane of lanes) lane.updateFigures();
    }
  }

  setPlayer(false);
  take.disabled = pause.disabled = false;
  requestAnimationFrame(frame);
}
