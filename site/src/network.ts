export interface Network {
  ping: number;
  jitter: number;
  loss: number;
  burst: number;
}

const FIELDS: { key: keyof Network; label: string; unit: string; max: number; step: number }[] = [
  { key: 'ping', label: 'Ping', unit: ' ms', max: 400, step: 5 },
  { key: 'jitter', label: 'Jitter', unit: ' ms', max: 80, step: 1 },
  { key: 'loss', label: 'Packet loss', unit: '%', max: 30, step: 0.5 },
  { key: 'burst', label: 'Burstiness', unit: '%', max: 100, step: 5 },
];

const DEFAULT: Network = { ping: 160, jitter: 20, loss: 4, burst: 30 };

const PRESETS: [string, Network][] = [
  ['Same room', { ping: 5, jitter: 1, loss: 0, burst: 0 }],
  ['Home Wi-Fi', { ping: 40, jitter: 8, loss: 0.5, burst: 20 }],
  ['Mobile 4G', { ping: 90, jitter: 25, loss: 2, burst: 40 }],
  ['Across the world', { ping: 260, jitter: 15, loss: 1, burst: 20 }],
  ['Train tunnel', { ping: 140, jitter: 35, loss: 15, burst: 60 }],
];

/** Fills in the sliders and presets, and reports every change. Loss and burst are percentages. */
export function mountNetwork(form: HTMLElement, onChange: (net: Network) => void): void {
  const net = { ...DEFAULT };
  const sliders = form.querySelector('.sliders')!;
  const presets = form.querySelector('.presets')!;

  const rows = FIELDS.map(({ key, label, unit, max, step }) => {
    const row = document.createElement('div');
    row.className = 'slider';
    const id = `net-${key}`;
    row.innerHTML = `
      <label for="${id}">${label}</label><output for="${id}"></output>
      <input type="range" id="${id}" min="0" max="${max}" step="${step}">`;
    const input = row.querySelector('input')!;
    const output = row.querySelector('output')!;
    input.addEventListener('input', () => {
      net[key] = input.valueAsNumber;
      update();
    });
    sliders.append(row);
    return () => {
      input.value = String(net[key]);
      input.style.setProperty('--fill', `${(net[key] / max) * 100}%`);
      input.setAttribute('aria-valuetext', `${net[key]}${unit}`);
      output.textContent = `${net[key]}${unit}`;
    };
  });

  const buttons = PRESETS.map(([name, preset]) => {
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'btn ghost';
    button.textContent = name;
    button.addEventListener('click', () => {
      Object.assign(net, preset);
      update();
    });
    presets.append(button);
    return () => {
      const active = FIELDS.every(({ key }) => net[key] === preset[key]);
      button.setAttribute('aria-pressed', String(active));
    };
  });

  function update(): void {
    for (const refresh of [...rows, ...buttons]) refresh();
    onChange(net);
  }

  // After a mouse or a finger, hand the arrow keys and space back to the game.
  form.addEventListener('pointerup', () => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  update();
}
