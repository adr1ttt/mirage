export interface Chart {
  title: string;
  /** How it was measured, in one sentence. */
  note: string;
  unit: string;
  /** One group per network, one bar per variant. */
  groups: { label: string; without: number; with: number }[];
}

/** From `cargo run --release -p lab`: 40 bot matches of two virtual minutes per bar. */
export const RESULTS: Chart[] = [
  {
    title: 'Time from button to screen',
    note: 'Average over 40 simulated bot matches of two minutes each, not counting the display.',
    unit: ' ms',
    groups: [
      { label: 'Home Wi-Fi, 45 ms ping', without: 66.7, with: 16.7 },
      { label: 'Mobile 4G, 90 ms ping', without: 117.9, with: 16.7 },
      { label: 'Across the world, 200 ms ping', without: 150.1, with: 16.7 },
      { label: 'Terrible, 250 ms ping and 12% loss', without: 254.3, with: 16.9 },
    ],
  },
  {
    title: 'Frames spent frozen',
    note: 'From the same matches. Without Mirage, the delay is already tuned to each network.',
    unit: '%',
    groups: [
      { label: 'Home Wi-Fi, 45 ms ping', without: 0.04, with: 0 },
      { label: 'Mobile 4G, 90 ms ping', without: 0.92, with: 0.01 },
      { label: 'Across the world, 200 ms ping', without: 0.12, with: 0 },
      { label: 'Terrible, 250 ms ping and 12% loss', without: 1.6, with: 0.52 },
    ],
  },
];

export function mountResults(section: HTMLElement, charts = RESULTS): void {
  section.querySelector('.charts')!.replaceChildren(...charts.map(drawChart));
}

function drawChart(chart: Chart): HTMLElement {
  const figure = document.createElement('figure');
  figure.className = 'panel chart';
  const caption = figure.appendChild(document.createElement('figcaption'));
  caption.append(element('h3', chart.title), element('p', chart.note));

  const top = Math.max(...chart.groups.flatMap((g) => [g.without, g.with]), Number.MIN_VALUE);
  for (const group of chart.groups) {
    const block = figure.appendChild(document.createElement('div'));
    block.className = 'bars';
    block.append(element('h4', group.label));
    for (const [name, value, kind] of [
      ['Without Mirage', group.without, 'without'],
      ['With Mirage', group.with, 'with'],
    ] as const) {
      const row = block.appendChild(document.createElement('div'));
      row.className = `bar ${kind}`;
      const track = document.createElement('i');
      track.style.setProperty('--size', String(value / top));
      row.append(element('span', name), track, element('b', `${value.toLocaleString('en')}${chart.unit}`));
    }
  }
  return figure;
}

function element(tag: string, text: string): HTMLElement {
  const el = document.createElement(tag);
  el.textContent = text;
  return el;
}
