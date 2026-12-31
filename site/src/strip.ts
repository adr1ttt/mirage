import { ACCENT, INK, STALL, rgba } from './theme';

const CELLS = 120;
/** Depth drawn at full height, the most frames Mirage will guess ahead. */
const FULL_DEPTH = 12;

/** Draws driver steps as bars, newest on the right. */
export function drawStrip(canvas: HTMLCanvasElement, cells: Int16Array): void {
  const dpr = Math.min(devicePixelRatio, 2);
  const w = Math.round(canvas.clientWidth * dpr);
  const h = Math.round(canvas.clientHeight * dpr);
  if (canvas.width !== w || canvas.height !== h) {
    canvas.width = w;
    canvas.height = h;
  }
  const ctx = canvas.getContext('2d');
  if (!ctx || w === 0) return;

  ctx.clearRect(0, 0, w, h);
  const step = w / CELLS;
  const low = Math.max(2, h * 0.1);
  const first = CELLS - cells.length;
  cells.forEach((cell, i) => {
    const x = Math.round((first + i) * step);
    const next = Math.round((first + i + 1) * step);
    if (cell < 0) {
      // No gap between stalls: a freeze reads as one solid block.
      ctx.fillStyle = STALL;
      ctx.fillRect(x, 0, next - x, h);
      return;
    }
    const gap = Math.max(1, Math.round(step * 0.2));
    const tall = cell === 0 ? low : low + (h - low) * Math.min(1, cell / FULL_DEPTH);
    ctx.fillStyle = cell === 0 ? rgba(INK, 0.28) : ACCENT;
    ctx.fillRect(x, h - tall, Math.max(1, next - x - gap), tall);
  });
}
