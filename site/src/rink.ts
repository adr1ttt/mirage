import { INK, TEAM, displayFont, rgba } from './theme';

/** Field geometry, the same numbers as `crates/puck/src/lib.rs`. */
export const W = 960;
export const H = 540;
export const PLAYER_R = 22;
export const BALL_R = 12;
export const GOAL_TOP = 180;
export const GOAL_BOTTOM = 360;
const GOAL_DEPTH = 36;
const CORNER = 120;

/** Space around the field for the rails and the nets. */
export const MARGIN_X = 48;
export const MARGIN_Y = 26;
export const FULL_W = W + MARGIN_X * 2;
export const FULL_H = H + MARGIN_Y * 2;

const RAIL = 12;

export interface Sprite {
  image: HTMLCanvasElement;
  /** Half the side length, in field units. */
  half: number;
}

/** A canvas whose units are field units, `scale` pixels each, origin at the field's corner. */
function layer(w: number, h: number, scale: number, ox: number, oy: number): CanvasRenderingContext2D {
  const canvas = document.createElement('canvas');
  canvas.width = Math.ceil(w * scale);
  canvas.height = Math.ceil(h * scale);
  const ctx = canvas.getContext('2d')!;
  ctx.setTransform(scale, 0, 0, scale, ox * scale, oy * scale);
  return ctx;
}

/** Everything that only changes when somebody scores. */
export function paintRink(scale: number, score: readonly [number, number]): HTMLCanvasElement {
  const ctx = layer(FULL_W, FULL_H, scale, MARGIN_X, MARGIN_Y);
  paintRails(ctx);
  paintNets(ctx);
  ctx.save();
  roundRect(ctx, 0, 0, W, H, 18);
  ctx.clip();
  paintIce(ctx);
  paintScore(ctx, score);
  paintLines(ctx);
  paintGoalLight(ctx);
  ctx.restore();
  return ctx.canvas;
}

function paintNets(ctx: CanvasRenderingContext2D): void {
  for (const side of [0, 1] as const) {
    const out = side === 0 ? -1 : 1;
    const line = side === 0 ? 0 : W;
    const back = line + out * GOAL_DEPTH;
    const fill = ctx.createLinearGradient(line, 0, back, 0);
    fill.addColorStop(0, rgba(TEAM[side], 0.75));
    fill.addColorStop(1, rgba(TEAM[side], 0.16));
    const corners = side === 0 ? [8, 0, 0, 8] : [0, 8, 8, 0];
    roundRect(ctx, Math.min(line, back), GOAL_TOP, GOAL_DEPTH, GOAL_BOTTOM - GOAL_TOP, corners);
    ctx.fillStyle = '#0c0d12';
    ctx.fill();
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = rgba(TEAM[side], 0.9);
    ctx.lineWidth = 2.5;
    ctx.stroke();
  }
}

function paintRails(ctx: CanvasRenderingContext2D): void {
  // Four pieces, leaving both goal mouths open.
  const metal = ctx.createLinearGradient(0, -RAIL, 0, H + RAIL);
  metal.addColorStop(0, '#59616f');
  metal.addColorStop(0.12, '#2b303b');
  metal.addColorStop(1, '#1d212a');
  ctx.strokeStyle = metal;
  ctx.lineWidth = RAIL;
  ctx.lineCap = 'butt';
  const o = RAIL / 2;
  const r = 24;
  ctx.beginPath();
  ctx.moveTo(-o, GOAL_TOP);
  ctx.arcTo(-o, -o, W / 2, -o, r);
  ctx.arcTo(W + o, -o, W + o, GOAL_TOP, r);
  ctx.lineTo(W + o, GOAL_TOP);
  ctx.moveTo(-o, GOAL_BOTTOM);
  ctx.arcTo(-o, H + o, W / 2, H + o, r);
  ctx.arcTo(W + o, H + o, W + o, GOAL_BOTTOM, r);
  ctx.lineTo(W + o, GOAL_BOTTOM);
  ctx.stroke();
}

function paintIce(ctx: CanvasRenderingContext2D): void {
  ctx.fillStyle = '#10141c';
  ctx.fillRect(0, 0, W, H);

  // A floodlight on each quarter and a wide spill in the middle, fading into the corners.
  ctx.globalCompositeOperation = 'lighter';
  const pools = [
    [W * 0.5, H * 0.5, 560, 0.15],
    [W * 0.25, H * 0.17, 300, 0.14],
    [W * 0.75, H * 0.17, 300, 0.14],
    [W * 0.25, H * 0.83, 300, 0.1],
    [W * 0.75, H * 0.83, 300, 0.1],
  ] as const;
  for (const [x, y, r, strength] of pools) {
    const pool = ctx.createRadialGradient(x, y, 0, x, y, r);
    pool.addColorStop(0, `rgba(150, 180, 220, ${strength})`);
    pool.addColorStop(0.5, `rgba(130, 160, 205, ${strength * 0.45})`);
    pool.addColorStop(1, 'rgba(110, 140, 190, 0)');
    ctx.fillStyle = pool;
    ctx.fillRect(0, 0, W, H);
  }
  ctx.globalCompositeOperation = 'source-over';

  // The air holes of an air hockey table.
  ctx.fillStyle = 'rgba(4, 6, 10, 0.5)';
  for (let x = 20; x < W; x += 23) {
    for (let y = 17; y < H; y += 23) ctx.fillRect(x - 0.9, y - 0.9, 1.8, 1.8);
  }
}

function paintScore(ctx: CanvasRenderingContext2D, score: readonly [number, number]): void {
  ctx.font = displayFont(330);
  ctx.textAlign = 'center';
  ctx.textBaseline = 'alphabetic';
  for (const side of [0, 1] as const) {
    ctx.fillStyle = rgba(TEAM[side], 0.13);
    ctx.fillText(String(score[side]), side === 0 ? W * 0.27 : W * 0.73, H / 2 + 118);
  }
}

function paintLines(ctx: CanvasRenderingContext2D): void {
  ctx.lineWidth = 3;
  ctx.strokeStyle = rgba(INK, 0.3);
  ctx.beginPath();
  ctx.moveTo(W / 2, 0);
  ctx.lineTo(W / 2, H);
  ctx.moveTo(W / 2 + 82, H / 2);
  ctx.arc(W / 2, H / 2, 82, 0, Math.PI * 2);
  ctx.stroke();
  ctx.fillStyle = rgba(INK, 0.5);
  ctx.beginPath();
  ctx.arc(W / 2, H / 2, 7, 0, Math.PI * 2);
  ctx.fill();

  for (const side of [0, 1] as const) {
    ctx.strokeStyle = rgba(TEAM[side], 0.4);
    ctx.beginPath();
    const facing = side === 0 ? 0 : Math.PI;
    ctx.arc(side === 0 ? 0 : W, H / 2, 118, facing - Math.PI / 2, facing + Math.PI / 2);
    ctx.stroke();
  }

  // Players cannot go past these, the puck can.
  const reach = CORNER - PLAYER_R * Math.SQRT2;
  ctx.lineWidth = 2;
  ctx.strokeStyle = rgba(INK, 0.16);
  ctx.beginPath();
  for (const [x, dx] of [[0, reach], [W, -reach]] as const) {
    for (const [y, dy] of [[0, reach], [H, -reach]] as const) {
      ctx.moveTo(x + dx, y);
      ctx.lineTo(x, y + dy);
    }
  }
  ctx.stroke();

  roundRect(ctx, 1.5, 1.5, W - 3, H - 3, 17);
  ctx.lineWidth = 3;
  ctx.strokeStyle = rgba(INK, 0.62);
  ctx.stroke();
}

function paintGoalLight(ctx: CanvasRenderingContext2D): void {
  for (const side of [0, 1] as const) {
    const x = side === 0 ? 0 : W;
    ctx.fillStyle = '#10141c';
    ctx.fillRect(side === 0 ? 0 : W - 4, GOAL_TOP, 4, GOAL_BOTTOM - GOAL_TOP);
    ctx.save();
    ctx.translate(x, H / 2);
    ctx.scale(1, 1.15);
    const spill = ctx.createRadialGradient(0, 0, 0, 0, 0, 190);
    spill.addColorStop(0, rgba(TEAM[side], 0.36));
    spill.addColorStop(0.4, rgba(TEAM[side], 0.12));
    spill.addColorStop(1, rgba(TEAM[side], 0));
    ctx.globalCompositeOperation = 'lighter';
    ctx.fillStyle = spill;
    ctx.fillRect(-190, -190, 380, 380);
    ctx.restore();
    ctx.fillStyle = TEAM[side];
    ctx.fillRect(side === 0 ? 0 : W - 4, GOAL_TOP, 4, GOAL_BOTTOM - GOAL_TOP);
  }
}

function sprite(half: number, scale: number, paint: (ctx: CanvasRenderingContext2D) => void): Sprite {
  const ctx = layer(half * 2, half * 2, scale, half, half);
  paint(ctx);
  return { image: ctx.canvas, half };
}

function disc(ctx: CanvasRenderingContext2D, r: number, fill: string | CanvasGradient): void {
  ctx.beginPath();
  ctx.arc(0, 0, r, 0, Math.PI * 2);
  ctx.fillStyle = fill;
  ctx.fill();
}

function dropShadow(ctx: CanvasRenderingContext2D, r: number): void {
  ctx.save();
  ctx.translate(3, 7);
  const shade = ctx.createRadialGradient(0, 0, r * 0.6, 0, 0, r * 1.35);
  shade.addColorStop(0, 'rgba(0, 0, 0, 0.6)');
  shade.addColorStop(1, 'rgba(0, 0, 0, 0)');
  disc(ctx, r * 1.35, shade);
  ctx.restore();
}

/** Light falls from the top left on every piece. */
function lit(ctx: CanvasRenderingContext2D, r: number, light: string, mid: string, dark: string): CanvasGradient {
  const fill = ctx.createLinearGradient(-r * 0.6, -r, r * 0.6, r);
  fill.addColorStop(0, light);
  fill.addColorStop(0.45, mid);
  fill.addColorStop(1, dark);
  return fill;
}

/** A mallet seen from above: rim, recess and grip. */
export function paintPlayer(side: 0 | 1, scale: number): Sprite {
  const [light, mid, dark, recess] =
    side === 0
      ? ['#ffb3a6', '#ff5a4e', '#b32a27', '#8f1f20']
      : ['#e2f4ff', '#7cc8ff', '#3179b4', '#22608f'];
  return sprite(PLAYER_R * 2.2, scale, (ctx) => {
    const glow = ctx.createRadialGradient(0, 0, PLAYER_R * 0.8, 0, 0, PLAYER_R * 2.1);
    glow.addColorStop(0, rgba(TEAM[side], 0.34));
    glow.addColorStop(1, rgba(TEAM[side], 0));
    disc(ctx, PLAYER_R * 2.1, glow);
    dropShadow(ctx, PLAYER_R);
    disc(ctx, PLAYER_R, lit(ctx, PLAYER_R, light, mid, dark));
    disc(ctx, PLAYER_R * 0.74, lit(ctx, PLAYER_R * 0.74, recess, dark, mid));
    disc(ctx, PLAYER_R * 0.5, lit(ctx, PLAYER_R * 0.5, light, mid, dark));
  });
}

export function paintBall(scale: number): Sprite {
  return sprite(BALL_R * 2.6, scale, (ctx) => {
    const glow = ctx.createRadialGradient(0, 0, BALL_R * 0.8, 0, 0, BALL_R * 2.5);
    glow.addColorStop(0, rgba(INK, 0.35));
    glow.addColorStop(1, rgba(INK, 0));
    disc(ctx, BALL_R * 2.5, glow);
    dropShadow(ctx, BALL_R);
    disc(ctx, BALL_R, lit(ctx, BALL_R, '#ffffff', '#e8eef6', '#8d9aae'));
    disc(ctx, BALL_R * 0.66, lit(ctx, BALL_R * 0.66, '#b9c4d4', '#dfe6ef', '#ffffff'));
  });
}

/** Light that floods out of a goal when it is scored in. */
export function paintFlash(side: 0 | 1, scale: number): Sprite {
  return sprite(420, scale * 0.25, (ctx) => {
    const light = ctx.createRadialGradient(0, 0, 0, 0, 0, 420);
    light.addColorStop(0, rgba(TEAM[side], 0.9));
    light.addColorStop(0.3, rgba(TEAM[side], 0.35));
    light.addColorStop(1, rgba(TEAM[side], 0));
    disc(ctx, 420, light);
  });
}

function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number | number[]): void {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}
