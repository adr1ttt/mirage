/** Canvas copies of the colours in style.css. */
export const TEAM = ['#ff5a4e', '#7cc8ff'] as const;
export const ACCENT = '#d6f36a';
export const STALL = '#ffb23e';
export const INK = '#eef2f7';

const DISPLAY = '"Archivo Variable", Archivo, "Arial Black", sans-serif';

export function displayFont(px: number): string {
  return `850 expanded ${px}px ${DISPLAY}`;
}

export function rgba(hex: string, alpha: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}
