import { BALL_R, GOAL_BOTTOM, GOAL_TOP, H, PLAYER_R, W } from './rink';
import { INK, TEAM } from './theme';
import { BALL, FRAME, GOAL, KICK_T, PHASE, PHASE_ARG, PLAYER, SCORE, VX, VY, X, Y } from './view';

const MAX_SPARKS = 160;
const HIT_SPEED = 4;
/** How close to a wall or a player the puck must be for a sharp turn to count as a hit. */
const HIT_SLACK = 16;
/** A rollback can undo an event and bring it back this many frames later. Show it once. */
const REPEAT_FRAMES = 12;
const RING_MS = 260;
const FLASH_MS = 700;
const SHAKE_MS = 280;
const SHAKE_UNITS = 6;

interface Spark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  age: number;
  life: number;
  color: string;
}

interface Ring {
  x: number;
  y: number;
  age: number;
  color: string;
}

type Kind = 'hit' | 'kick0' | 'kick1' | 'goal';

/**
 * Turns differences between two drawn states into sparks, rings and flashes.
 * Nothing in the match says "a kick happened", because a rollback may decide
 * later that it did not.
 */
export class Effects {
  readonly rings: Ring[] = [];
  private sparks: Spark[] = [];
  private lastShown = new Map<Kind, number>();
  private flash = { side: 0 as 0 | 1, age: Infinity };
  private shakeAge = Infinity;

  constructor(private readonly calm: () => boolean) {}

  /** `before` and `after` are consecutive drawn views. `rewound` is true if a rollback lies between them. */
  watch(before: Float32Array, after: Float32Array, rewound: boolean): void {
    const frame = after[FRAME]!;
    for (const side of [0, 1] as const) {
      const p = PLAYER[side];
      if (after[p + KICK_T]! > before[p + KICK_T]! && this.isNew(side === 0 ? 'kick0' : 'kick1', frame)) {
        this.rings.push({ x: after[p + X]!, y: after[p + Y]!, age: 0, color: TEAM[side] });
      }
    }

    if (after[PHASE] === GOAL && before[PHASE] === 0 && this.isNew('goal', frame)) {
      this.goal(after[PHASE_ARG] === 0 ? 0 : 1);
    }

    const dvx = after[BALL + VX]! - before[BALL + VX]!;
    const dvy = after[BALL + VY]! - before[BALL + VY]!;
    // Kickoff moves the puck by hand, and that is not a hit.
    const sameRally = after[SCORE] === before[SCORE] && after[SCORE + 1] === before[SCORE + 1] && after[PHASE] === 0 && before[PHASE] === 0;
    const force = Math.hypot(dvx, dvy);
    if (sameRally && force > (rewound ? HIT_SPEED * 1.5 : HIT_SPEED)) {
      const contact = findContact(after);
      if (contact && this.isNew('hit', frame)) this.hit(contact, dvx / force, dvy / force, force);
    }
  }

  private isNew(kind: Kind, frame: number): boolean {
    const last = this.lastShown.get(kind) ?? -Infinity;
    // Frames run backwards when a new match starts.
    if (frame >= last - REPEAT_FRAMES && frame < last + REPEAT_FRAMES) return false;
    this.lastShown.set(kind, frame);
    return true;
  }

  private hit(at: Contact, nx: number, ny: number, force: number): void {
    const count = Math.min(14, 3 + force * 0.7);
    for (let i = 0; i < count; i++) {
      const angle = Math.atan2(ny, nx) + (Math.random() - 0.5) * 2.2;
      this.spark(at.x, at.y, angle, (0.08 + Math.random() * 0.2) * (0.6 + force / 22), 160 + Math.random() * 220, at.color);
    }
  }

  private goal(by: 0 | 1): void {
    const side = by === 0 ? 1 : 0;
    this.flash = { side, age: 0 };
    this.shakeAge = 0;
    const x = side === 0 ? 0 : W;
    for (let i = 0; i < 80; i++) {
      const y = GOAL_TOP + Math.random() * (GOAL_BOTTOM - GOAL_TOP);
      const angle = (side === 0 ? 0 : Math.PI) + (Math.random() - 0.5) * 2.4;
      const color = i % 4 === 0 ? INK : TEAM[side];
      this.spark(x, y, angle, 0.1 + Math.random() * 0.6, 350 + Math.random() * 650, color);
    }
  }

  private spark(x: number, y: number, angle: number, speed: number, life: number, color: string): void {
    if (this.calm() || this.sparks.length >= MAX_SPARKS) return;
    this.sparks.push({ x, y, vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, age: 0, life, color });
  }

  step(dt: number): void {
    const drag = Math.exp(-dt / 260);
    for (const s of this.sparks) {
      s.age += dt;
      s.x += s.vx * dt;
      s.y += s.vy * dt;
      s.vx *= drag;
      s.vy *= drag;
    }
    for (const r of this.rings) r.age += dt;
    this.flash.age += dt;
    this.shakeAge += dt;
    this.sparks = this.sparks.filter((s) => s.age < s.life);
    while (this.rings[0] && this.rings[0].age > RING_MS) this.rings.shift();
  }

  shake(): [number, number] {
    if (this.calm() || this.shakeAge > SHAKE_MS) return [0, 0];
    const fade = (1 - this.shakeAge / SHAKE_MS) ** 2 * SHAKE_UNITS;
    return [Math.sin(this.shakeAge * 0.09) * fade, Math.cos(this.shakeAge * 0.07) * fade];
  }

  /** The goal lit up by the last score, and how brightly. */
  goalFlash(): { side: 0 | 1; strength: number } {
    return { side: this.flash.side, strength: Math.max(0, 1 - this.flash.age / FLASH_MS) ** 2 };
  }

  draw(ctx: CanvasRenderingContext2D): void {
    for (const ring of this.rings) {
      const t = ring.age / RING_MS;
      ctx.globalAlpha = (1 - t) ** 1.5;
      ctx.strokeStyle = ring.color;
      ctx.lineWidth = 6 * (1 - t) + 1;
      ctx.beginPath();
      ctx.arc(ring.x, ring.y, PLAYER_R + 4 + 34 * (1 - (1 - t) ** 3), 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.lineWidth = 2.6;
    ctx.lineCap = 'round';
    for (const s of this.sparks) {
      ctx.globalAlpha = 1 - s.age / s.life;
      ctx.strokeStyle = s.color;
      ctx.beginPath();
      ctx.moveTo(s.x, s.y);
      ctx.lineTo(s.x - s.vx * 34, s.y - s.vy * 34);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }
}

interface Contact {
  x: number;
  y: number;
  color: string;
}

function findContact(view: Float32Array): Contact | undefined {
  const x = view[BALL + X]!;
  const y = view[BALL + Y]!;
  for (const side of [0, 1] as const) {
    const dx = x - view[PLAYER[side] + X]!;
    const dy = y - view[PLAYER[side] + Y]!;
    const gap = Math.hypot(dx, dy);
    if (gap < PLAYER_R + BALL_R + HIT_SLACK && gap > 0) {
      return { x: x - (dx / gap) * BALL_R, y: y - (dy / gap) * BALL_R, color: TEAM[side] };
    }
  }
  const reach = BALL_R + HIT_SLACK;
  if (y < reach) return { x, y: 0, color: INK };
  if (y > H - reach) return { x, y: H, color: INK };
  if (x < reach) return { x: 0, y, color: INK };
  if (x > W - reach) return { x: W, y, color: INK };
  return undefined;
}
