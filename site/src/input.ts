const UP = 1;
const DOWN = 2;
const LEFT = 4;
const RIGHT = 8;
const DASH = 16;
const KICK = 32;

const KEYS: Record<string, number> = {
  KeyW: UP,
  ArrowUp: UP,
  KeyS: DOWN,
  ArrowDown: DOWN,
  KeyA: LEFT,
  ArrowLeft: LEFT,
  KeyD: RIGHT,
  ArrowRight: RIGHT,
  Space: DASH,
  KeyJ: KICK,
  ShiftLeft: KICK,
  ShiftRight: KICK,
};

/** Reads stop when a match ends or scrolls away, and the controls let go. */
const IDLE_MS = 300;
const STICK_REACH = 44;
const STICK_DEAD = 12;

const held = new Set<string>();
/** Presses since the last read, so a tap shorter than a frame still counts. */
let tapped = 0;
let stick = 0;
let padButtons = 0;
let everTouched = false;
let lastRead = -Infinity;
let wouldTakeOver: () => boolean = () => false;

/** The buttons held now. Calling this every frame is what marks a match as being played. */
export function readButtons(): number {
  lastRead = performance.now();
  if (coarse.matches || everPointerTouch) showPad();
  const now = peekButtons();
  tapped = 0;
  return now;
}

/** Same as `readButtons`, without claiming the controls. */
export function peekButtons(): number {
  let bits = tapped | stick | padButtons | gamepadButtons();
  for (const code of held) bits |= KEYS[code] ?? 0;
  return bits;
}

/** Whether the player has used any control since the page loaded. */
export function touched(): boolean {
  return everTouched;
}

/** Whether some match on the page is reading the controls. */
export function playing(): boolean {
  return performance.now() - lastRead < IDLE_MS;
}

/** Also swallow the very first key press when it is about to start a game. */
export function claimFirstPress(when: () => boolean): void {
  wouldTakeOver = when;
}

/** True when the focused control needs this key for itself. */
function neededByFocus(target: EventTarget | null, code: string): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.matches('input[type=range]')) return code.startsWith('Arrow');
  if (target.matches('input:not([type=checkbox]), textarea, select') || target.isContentEditable) return true;
  return code === 'Space' && target.matches('button, a, summary, input');
}

addEventListener('keydown', (e) => {
  const bit = KEYS[e.code];
  if (bit === undefined || e.ctrlKey || e.metaKey || e.altKey) return;
  if (neededByFocus(e.target, e.code)) return;
  if (playing() || wouldTakeOver()) e.preventDefault();
  if (e.repeat) return;
  held.add(e.code);
  tapped |= bit;
  everTouched = true;
});
addEventListener('keyup', (e) => held.delete(e.code));
addEventListener('blur', () => held.clear());

function gamepadButtons(): number {
  let bits = 0;
  for (const pad of navigator.getGamepads?.() ?? []) {
    if (!pad) continue;
    const x = pad.axes[0] ?? 0;
    const y = pad.axes[1] ?? 0;
    const down = (i: number) => pad.buttons[i]?.pressed ?? false;
    if (y < -0.4 || down(12)) bits |= UP;
    if (y > 0.4 || down(13)) bits |= DOWN;
    if (x < -0.4 || down(14)) bits |= LEFT;
    if (x > 0.4 || down(15)) bits |= RIGHT;
    if (down(0)) bits |= DASH;
    if (down(2) || down(7)) bits |= KICK;
  }
  if (bits) everTouched = true;
  return bits;
}

const coarse = matchMedia('(pointer: coarse)');
let everPointerTouch = false;
addEventListener('pointerdown', (e) => {
  if (e.pointerType === 'touch') everPointerTouch = true;
});

let pad: HTMLElement | undefined;

function showPad(): void {
  pad ??= buildPad();
  if (!pad.hidden) return;
  pad.hidden = false;
  document.body.classList.add('pad-open');
  const watch = setInterval(() => {
    if (playing() || !pad) return;
    pad.hidden = true;
    stick = padButtons = 0;
    document.body.classList.remove('pad-open');
    clearInterval(watch);
  }, IDLE_MS);
}

function buildPad(): HTMLElement {
  const root = document.createElement('div');
  root.className = 'pad';
  root.hidden = true;
  root.innerHTML = `
    <div class="pad-stick" role="img" aria-label="Drag to move"><i></i></div>
    <button type="button" class="pad-btn">Dash</button>
    <button type="button" class="pad-btn">Kick</button>`;
  document.body.append(root);

  const zone = root.querySelector<HTMLElement>('.pad-stick')!;
  const knob = zone.querySelector<HTMLElement>('i')!;
  const follow = (e: PointerEvent) => {
    const box = zone.getBoundingClientRect();
    const dx = e.clientX - box.left - box.width / 2;
    const dy = e.clientY - box.top - box.height / 2;
    const length = Math.hypot(dx, dy);
    const scale = Math.min(1, STICK_REACH / (length || 1));
    knob.style.translate = `${dx * scale}px ${dy * scale}px`;
    stick = length < STICK_DEAD ? 0 : eightWay(dx / length, dy / length);
  };
  zone.addEventListener('pointerdown', (e) => {
    everTouched = true;
    zone.setPointerCapture(e.pointerId);
    follow(e);
  });
  zone.addEventListener('pointermove', (e) => {
    if (zone.hasPointerCapture(e.pointerId)) follow(e);
  });
  zone.addEventListener('lostpointercapture', () => {
    stick = 0;
    knob.style.translate = '';
  });

  root.querySelectorAll('button').forEach((button, i) => {
    const bit = i === 0 ? DASH : KICK;
    button.addEventListener('pointerdown', (e) => {
      everTouched = true;
      button.setPointerCapture(e.pointerId);
      padButtons |= bit;
      tapped |= bit;
    });
    button.addEventListener('lostpointercapture', () => (padButtons &= ~bit));
  });
  root.addEventListener('contextmenu', (e) => e.preventDefault());
  return root;
}

function eightWay(x: number, y: number): number {
  // sin(22.5 degrees) splits the circle into eight equal wedges.
  const edge = 0.383;
  return (y < -edge ? UP : 0) | (y > edge ? DOWN : 0) | (x < -edge ? LEFT : 0) | (x > edge ? RIGHT : 0);
}
