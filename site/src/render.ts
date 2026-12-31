import { Effects } from './effects';
import { BALL_R, FULL_H, FULL_W, H, MARGIN_X, MARGIN_Y, PLAYER_R, W, paintBall, paintFlash, paintPlayer, paintRink } from './rink';
import type { Sprite } from './rink';
import { INK, TEAM, displayFont, rgba } from './theme';
import { BALL, DASH_T, FRAME, GOAL, OVER, PHASE, PHASE_ARG, PLAYER, SCORE, VX, VY, X, Y } from './view';

const FRAME_MS = 1000 / 60;
/** A correction shrinks by a factor of e this often, so it is gone after about 100 ms. */
const BLEND_MS = 28;
/** Past this a slide looks odder than a jump. */
const SNAP_UNITS = 150;
/** Longer than anything can move in a frame, so it must have been put there. */
const TELEPORT_UNITS = 70;
const TRAIL_MS = 190;
const DASH_TRAIL_MS = 170;

export interface DrawOptions {
  /** `[p1, ball, p0]` x and y pairs: where things were drawn, minus where they are now. */
  correction?: Float32Array;
  /** The match on the opponent's machine, to outline where they really are. */
  ghost?: Float32Array;
  you: 0 | 1;
  /** Direction bits held right now, drawn before the match reacts to them. */
  pressed?: number;
}

interface Point {
  x: number;
  y: number;
}

interface TrailPoint extends Point {
  at: number;
  on: boolean;
}

/** One moving thing: where it is drawn and where it has been. */
class Body {
  readonly drawn: Point = { x: 0, y: 0 };
  readonly trail: TrailPoint[] = [];
  private readonly offset: Point = { x: 0, y: 0 };

  constructor(
    /** Where its position starts in the view and in the correction. */
    readonly at: number,
    readonly correctionAt: number,
    private readonly trailMs: number,
  ) {}

  update(view: Float32Array, correction: Float32Array | undefined, ahead: number, dt: number, now: number, trailOn: boolean): void {
    if (correction) {
      this.offset.x += correction[this.correctionAt]!;
      this.offset.y += correction[this.correctionAt + 1]!;
      if (Math.hypot(this.offset.x, this.offset.y) > SNAP_UNITS) this.offset.x = this.offset.y = 0;
    }
    const x = view[this.at + X]! + view[this.at + VX]! * ahead + this.offset.x;
    const y = view[this.at + Y]! + view[this.at + VY]! * ahead + this.offset.y;
    const fade = Math.exp(-dt / BLEND_MS);
    this.offset.x *= fade;
    this.offset.y *= fade;

    if (Math.hypot(x - this.drawn.x, y - this.drawn.y) > TELEPORT_UNITS) this.trail.length = 0;
    this.drawn.x = x;
    this.drawn.y = y;
    this.trail.push({ x, y, at: now, on: trailOn });
    while (this.trail[0] && now - this.trail[0].at > this.trailMs) this.trail.shift();
  }
}

/** Draws a match on a canvas. Call `draw` once per animation frame. */
export class Arena {
  private readonly ctx: CanvasRenderingContext2D;
  private readonly reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
  private readonly effects = new Effects(() => this.reducedMotion.matches);
  private readonly players = [new Body(PLAYER[0], 4, DASH_TRAIL_MS), new Body(PLAYER[1], 0, DASH_TRAIL_MS)] as const;
  private readonly ball = new Body(BALL, 2, TRAIL_MS);

  private scale = 0;
  private rink: HTMLCanvasElement | undefined;
  private rinkScore = '';
  private sprites: { players: [Sprite, Sprite]; ball: Sprite; flash: [Sprite, Sprite] } | undefined;

  private previous: Float32Array | undefined;
  private frameSince = 0;
  private lastDraw = 0;

  constructor(private readonly canvas: HTMLCanvasElement) {
    this.ctx = canvas.getContext('2d')!;
    canvas.style.aspectRatio = `${FULL_W} / ${FULL_H}`;
    new ResizeObserver(() => this.resize()).observe(canvas);
    // The score is painted once, so repaint it when the real font arrives.
    void document.fonts.load(displayFont(100), '0').then(() => (this.rinkScore = ''));
    this.resize();
  }

  draw(view: Float32Array, opts: DrawOptions): void {
    if (this.scale === 0) return;
    const now = performance.now();
    const dt = Math.min(100, now - this.lastDraw);
    this.lastDraw = now;

    const rewound = opts.correction?.some((d) => d !== 0) ?? false;
    if (this.previous) this.effects.watch(this.previous, view, rewound);
    if (this.previous?.[FRAME] !== view[FRAME]) this.frameSince = now;
    this.previous = view;
    this.effects.step(dt);

    // The match moves 60 times a second. Carry things on between frames for
    // faster displays, but never more than one frame, so a stall still shows.
    const moving = view[PHASE] !== OVER;
    const ahead = moving ? Math.min(1, (now - this.frameSince) / FRAME_MS) : 0;
    for (const p of this.players) {
      p.update(view, opts.correction, ahead, dt, now, view[p.at + DASH_T]! > 0);
    }
    this.ball.update(view, opts.correction, ahead, dt, now, true);

    this.paint(view, opts);
  }

  private resize(): void {
    const dpr = Math.min(devicePixelRatio, 2);
    const w = Math.round(this.canvas.clientWidth * dpr);
    const h = Math.round(this.canvas.clientHeight * dpr);
    const scale = Math.min(w / FULL_W, h / FULL_H);
    if (w === this.canvas.width && h === this.canvas.height && scale === this.scale) return;
    this.canvas.width = w;
    this.canvas.height = h;
    this.scale = scale;
    this.rinkScore = '';
    if (scale === 0) return;
    this.sprites = {
      players: [paintPlayer(0, scale), paintPlayer(1, scale)],
      ball: paintBall(scale),
      flash: [paintFlash(0, scale), paintFlash(1, scale)],
    };
  }

  private paint(view: Float32Array, opts: DrawOptions): void {
    const { ctx, scale, sprites } = this;
    if (!sprites) return;
    const score = [view[SCORE]!, view[SCORE + 1]!] as const;
    if (this.rinkScore !== score.join()) {
      this.rink = paintRink(scale, score);
      this.rinkScore = score.join();
    }

    const [sx, sy] = this.effects.shake();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    ctx.drawImage(this.rink!, Math.round(sx * scale), Math.round(sy * scale));
    ctx.setTransform(scale, 0, 0, scale, (MARGIN_X + sx) * scale, (MARGIN_Y + sy) * scale);

    const flash = this.effects.goalFlash();
    if (flash.strength > 0) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(0, 0, W, H);
      ctx.clip();
      ctx.globalCompositeOperation = 'lighter';
      ctx.globalAlpha = flash.strength;
      this.stamp(sprites.flash[flash.side], flash.side === 0 ? 0 : W, H / 2);
      ctx.restore();
    }

    this.paintTrail(this.ball.trail, INK, BALL_R * 1.5, 0.32);
    for (const side of [0, 1] as const) {
      this.paintTrail(this.players[side].trail, TEAM[side], PLAYER_R * 1.7, 0.5);
    }

    const you = this.players[opts.you].drawn;
    ctx.strokeStyle = rgba(INK, 0.85);
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(you.x, you.y, PLAYER_R + 6, 0, Math.PI * 2);
    ctx.stroke();
    if (opts.pressed) this.paintPressed(you, opts.pressed);

    for (const side of [0, 1] as const) {
      this.stamp(sprites.players[side], this.players[side].drawn.x, this.players[side].drawn.y);
    }
    if (opts.ghost) this.paintGhost(opts.ghost, opts.you === 0 ? 1 : 0);
    this.stamp(sprites.ball, this.ball.drawn.x, this.ball.drawn.y);
    this.effects.draw(ctx);
    this.paintMessage(view);
  }

  private stamp(sprite: Sprite, x: number, y: number): void {
    this.ctx.drawImage(sprite.image, x - sprite.half, y - sprite.half, sprite.half * 2, sprite.half * 2);
  }

  /** A ribbon that widens and brightens towards the newest point. */
  private paintTrail(trail: readonly TrailPoint[], color: string, width: number, alpha: number): void {
    const points = trail.filter((p) => p.on);
    const tail = points[0];
    const head = points[points.length - 1];
    if (!tail || !head || Math.hypot(head.x - tail.x, head.y - tail.y) < 6) return;

    const { ctx } = this;
    const fill = ctx.createLinearGradient(tail.x, tail.y, head.x, head.y);
    fill.addColorStop(0, rgba(color, 0));
    fill.addColorStop(1, rgba(color, alpha));
    ctx.fillStyle = fill;
    ctx.beginPath();
    // Out along one edge and back along the other.
    for (const edge of [1, -1]) {
      for (let k = 0; k < points.length; k++) {
        const i = edge === 1 ? k : points.length - 1 - k;
        const p = points[i]!;
        const from = points[Math.max(0, i - 1)]!;
        const to = points[Math.min(points.length - 1, i + 1)]!;
        const length = Math.hypot(to.x - from.x, to.y - from.y) || 1;
        const half = (edge * width * (0.15 + (0.85 * i) / (points.length - 1))) / 2;
        ctx.lineTo(p.x - ((to.y - from.y) / length) * half, p.y + ((to.x - from.x) / length) * half);
      }
    }
    ctx.fill();
  }

  private paintGhost(truth: Float32Array, side: 0 | 1): void {
    const { ctx } = this;
    const x = truth[PLAYER[side] + X]!;
    const y = truth[PLAYER[side] + Y]!;
    const drawn = this.players[side].drawn;
    ctx.strokeStyle = TEAM[side];
    ctx.fillStyle = rgba(TEAM[side], 0.12);
    ctx.lineWidth = 2.5;
    ctx.globalAlpha = 0.5;
    ctx.beginPath();
    ctx.moveTo(drawn.x, drawn.y);
    ctx.lineTo(x, y);
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.setLineDash([8, 5]);
    ctx.beginPath();
    ctx.arc(x, y, PLAYER_R + 1, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
    ctx.setLineDash([]);
  }

  /** An arrowhead beside your disc showing the direction you are holding. */
  private paintPressed(at: Point, bits: number): void {
    const dx = (bits & 8 ? 1 : 0) - (bits & 4 ? 1 : 0);
    const dy = (bits & 2 ? 1 : 0) - (bits & 1 ? 1 : 0);
    if (dx === 0 && dy === 0) return;
    const { ctx } = this;
    ctx.save();
    ctx.translate(at.x, at.y);
    ctx.rotate(Math.atan2(dy, dx));
    ctx.fillStyle = INK;
    ctx.beginPath();
    ctx.moveTo(PLAYER_R + 24, 0);
    ctx.lineTo(PLAYER_R + 11, -9);
    ctx.lineTo(PLAYER_R + 11, 9);
    ctx.fill();
    ctx.restore();
  }

  private paintMessage(view: Float32Array): void {
    const phase = view[PHASE];
    if (phase !== GOAL && phase !== OVER) return;
    const side = view[PHASE_ARG] === 0 ? 0 : 1;
    const text = phase === GOAL ? 'Goal' : side === 0 ? 'Red wins' : 'Blue wins';
    const { ctx } = this;
    ctx.font = displayFont(phase === GOAL ? 150 : 120);
    ctx.textAlign = 'center';
    ctx.textBaseline = 'alphabetic';
    ctx.lineJoin = 'round';
    ctx.lineWidth = 16;
    ctx.strokeStyle = 'rgba(12, 13, 18, 0.75)';
    ctx.strokeText(text, W / 2, H / 2 + 46);
    ctx.fillStyle = TEAM[side];
    ctx.fillText(text, W / 2, H / 2 + 46);
  }
}
