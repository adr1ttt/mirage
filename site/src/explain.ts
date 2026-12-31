const FRAMES = 8;
const LATENCY = 3;
/** The other player holds right, then turns down on this frame. */
const TURN = 4;

type Move = 'right' | 'down';
const really = (frame: number): Move => (frame < TURN ? 'right' : 'down');

interface Step {
  /** The newest frame on your screen. */
  now: number;
  title: string;
  text: string;
  special?: 'arrived' | 'rewound' | 'replayed';
}

const STEPS: Step[] = [
  {
    now: 3,
    title: 'Guess',
    text: 'Your screen is at frame 3, but nothing they pressed in frames 1 to 3 has reached you yet. Mirage guesses they are still holding right and draws the frame without waiting.',
  },
  {
    now: 4,
    title: 'They turn',
    text: 'In frame 4 they turn down. You cannot know that yet, so on your screen they carry on to the right.',
  },
  {
    now: 6,
    title: 'The guess drifts',
    text: 'Two frames later the guess is still wrong. The outline is where they really are.',
  },
  {
    now: 7,
    title: 'The real input arrives',
    text: 'Their input for frame 4 gets here. It says down and Mirage had used right, so everything since frame 4 was built on a mistake.',
    special: 'arrived',
  },
  {
    now: 7,
    title: 'Rewind',
    text: 'Mirage saved a copy of the match at every frame. It puts back the one from just before frame 4.',
    special: 'rewound',
  },
  {
    now: 7,
    title: 'Replay',
    text: 'It runs frames 4 to 7 again with the real input, and guesses down for the rest. All of this happens between two screen updates, so you only see them slide into place.',
    special: 'replayed',
  },
  {
    now: 8,
    title: 'Back in step',
    text: 'The new guess is right, so the next inputs change nothing. Your own moves never waited for any of it.',
  },
];

interface Cell {
  move?: Move;
  state: 'empty' | 'travelling' | 'known' | 'guess' | 'wrong' | 'undone';
}

/** The row of real inputs: have they been pressed, and have they arrived? */
function realCell(step: Step, frame: number): Cell {
  if (frame > step.now) return { state: 'empty' };
  return { move: really(frame), state: frame <= step.now - LATENCY ? 'known' : 'travelling' };
}

/** The row Mirage simulates with. It guesses that the last known input is still held. */
function usedCell(step: Step, frame: number): Cell {
  if (frame > step.now) return { state: 'empty' };
  if (step.special === 'rewound' && frame >= TURN) return { state: 'undone' };
  const known = step.now - LATENCY;
  if (step.special === 'arrived' && frame >= TURN) return { move: 'right', state: 'wrong' };
  if (frame <= known) return { move: really(frame), state: 'known' };
  return { move: known > 0 ? really(known) : 'right', state: 'guess' };
}

const STATE_NAMES: Record<Cell['state'], string> = {
  empty: 'not reached yet',
  travelling: 'still on its way',
  known: 'known',
  guess: 'guessed',
  wrong: 'guessed wrong',
  undone: 'undone',
};

const ARROW = '<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M2.5 8h10M8.5 3.5 13 8l-4.5 4.5"/></svg>';

const START = { x: 34, y: 42 };
const STRIDE = { right: { x: 42, y: 0 }, down: { x: 0, y: 30 } };

/** Corners of a walk that starts at frame 0 and makes one move per frame. */
function walk(moves: Move[]): { x: number; y: number }[] {
  const points = [START];
  for (const move of moves) {
    const from = points[points.length - 1]!;
    points.push({ x: from.x + STRIDE[move].x, y: from.y + STRIDE[move].y });
  }
  return points;
}

const toPath = (points: { x: number; y: number }[]) => `M${points.map((p) => `${p.x} ${p.y}`).join('L')}`;

export function mountExplainer(root: HTMLElement): void {
  root.className = 'panel explain';
  root.innerHTML = `
    <div class="explain-top">
      <svg class="map" viewBox="0 0 370 210" role="img" aria-label="Path of the other player on your screen and in reality">
        <path class="map-real" /><path class="map-shown" />
        <g class="map-ghost"><circle r="13" /></g>
        <g class="map-disc"><circle r="13" /><circle r="6" /></g>
      </svg>
      <div class="explain-words">
        <div aria-live="polite"><h3></h3><p></p></div>
        <div class="stepper">
          <button type="button" class="btn ghost">Back</button>
          <button type="button" class="btn">Next step</button>
          <input type="range" min="0" max="${STEPS.length - 1}" value="0" step="1" aria-label="Step of the rollback">
        </div>
      </div>
    </div>
    <div>
      <table class="frames">
        <thead><tr><th scope="col">Frame</th></tr></thead>
        <tbody>
          <tr class="real"><th scope="row">They pressed</th></tr>
          <tr class="used"><th scope="row">Mirage used</th></tr>
        </tbody>
      </table>
    </div>
    <p class="legend">
      <span><i class="cell known"></i>arrived</span>
      <span><i class="cell travelling"></i>on its way</span>
      <span><i class="cell guess"></i>guess</span>
      <span><i class="cell wrong"></i>wrong guess</span>
    </p>`;

  const find = <T extends Element>(selector: string) => root.querySelector<T>(selector)!;
  const [back, next] = root.querySelectorAll('button');
  const slider = find<HTMLInputElement>('.stepper input');
  const heads = addCells(find('thead tr'), 'th');
  const realCells = addCells(find('.real'), 'td');
  const usedCells = addCells(find('.used'), 'td');
  heads.forEach((th, i) => {
    th.setAttribute('scope', 'col');
    th.textContent = String(i + 1);
  });

  function show(index: number): void {
    const step = STEPS[index]!;
    slider.value = String(index);
    slider.style.setProperty('--fill', `${(index / (STEPS.length - 1)) * 100}%`);
    slider.setAttribute('aria-valuetext', `${index + 1} of ${STEPS.length}: ${step.title}`);
    back!.disabled = index === 0;
    next!.textContent = index === STEPS.length - 1 ? 'Start over' : 'Next step';
    find('h3').textContent = `${index + 1}. ${step.title}`;
    find('.explain-words p').textContent = step.text;

    heads.forEach((th, i) => th.classList.toggle('now', i + 1 === step.now));
    realCells.forEach((td, i) => {
      paintCell(td, realCell(step, i + 1));
      td.classList.toggle('news', step.special === 'arrived' && i + 1 === TURN);
    });
    usedCells.forEach((td, i) => {
      paintCell(td, usedCell(step, i + 1));
      td.classList.toggle('again', step.special === 'replayed' && i + 1 >= TURN);
    });

    const frames = Array.from({ length: step.now }, (_, i) => i + 1);
    const used = frames.map((frame) => usedCell(step, frame).move).filter((move) => move !== undefined);
    const shown = walk(used);
    const real = walk(frames.map(really));
    find('.map-shown').setAttribute('d', toPath(shown));
    find('.map-real').setAttribute('d', toPath(real));
    place(find('.map-disc'), shown);
    place(find('.map-ghost'), real);
  }

  slider.addEventListener('input', () => show(slider.valueAsNumber));
  back!.addEventListener('click', () => show(slider.valueAsNumber - 1));
  next!.addEventListener('click', () => show((slider.valueAsNumber + 1) % STEPS.length));
  show(0);
}

function addCells(row: Element, tag: 'td' | 'th'): HTMLElement[] {
  return Array.from({ length: FRAMES }, () => row.appendChild(document.createElement(tag)));
}

function paintCell(td: HTMLElement, { move, state }: Cell): void {
  td.innerHTML = `<i class="cell ${state} ${move ?? ''}">${move ? ARROW : ''}</i><span class="sr">${move ?? ''} ${STATE_NAMES[state]}</span>`;
}

function place(el: SVGElement, path: { x: number; y: number }[]): void {
  const { x, y } = path[path.length - 1]!;
  el.style.transform = `translate(${x}px, ${y}px)`;
}
