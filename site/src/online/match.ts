import { Online } from '../wasm/mirage_wasm';
import { readButtons } from '../input';
import { Arena } from '../render';
import { drawStrip } from '../strip';
import { FRAME, Stat } from '../view';
import type { Control, Transport } from './transport';

export type EndReason = 'blocked' | 'left' | 'lost';

export interface MatchView {
  rink: HTMLCanvasElement;
  strip: HTMLCanvasElement;
  /** Called a few times a second with fresh numbers for the page to show. */
  update(status: MatchStatus): void;
  end(reason: EndReason): void;
}

export interface MatchStatus {
  running: boolean;
  friendAway: boolean;
  rematch: 'none' | 'asked' | 'offered';
  lagMs: number;
  frame: number;
  inputLagMs: number;
  fps: number;
  rollbacks: number;
  pingMs: number;
  desync: number;
  checks: number;
}

/** Slots of the stats array that only this page reads. */
const PING = 8;
const DESYNC = 10;
const CHECKS = 11;

const SILENCE_MS = 5000;
/** A friend who said they switched tabs gets longer, since phones freeze hidden pages. */
const AWAY_SILENCE_MS = 60_000;
const STATUS_EVERY_MS = 250;

/** Runs a connected match: pumps packets, steps the session, draws. */
export class Match {
  private online: Online;
  private readonly arena: Arena;
  /** Tags packets, so stragglers from the last match cannot reach the session of the next. */
  private round = 0;
  private iWantRematch = false;
  private friendWantsRematch = false;
  private friendAway = false;
  private lagMs = 0;
  private lastHeard = performance.now();
  private lastFrame = performance.now();
  private lastStatus = 0;
  private raf = 0;
  private heartbeat = 0;

  constructor(
    private readonly transport: Transport,
    private readonly you: 0 | 1,
    private readonly view: MatchView,
  ) {
    this.online = new Online(you);
    this.arena = new Arena(view.rink);
    document.addEventListener('visibilitychange', this.onVisibility);
    this.onVisibility();
    this.raf = requestAnimationFrame(this.frame);
  }

  packet(round: number, bytes: Uint8Array): void {
    this.lastHeard = performance.now();
    if (round === (this.round & 0xff)) this.online.receive(bytes, performance.now() * 1000);
  }

  control(message: Control): void {
    this.lastHeard = performance.now();
    if (message.type === 'away') this.friendAway = message.away;
    if (message.type === 'lag') this.applyLag(message.ms);
    if (message.type === 'rematch' && message.round === this.round + 1) {
      this.friendWantsRematch = true;
      this.maybeRematch();
    }
    this.report();
  }

  /** Both sides delay their own packets, so the setting is shared to make the total honest. */
  setLag(ms: number): void {
    this.applyLag(ms);
    this.transport.say({ type: 'lag', ms });
  }

  askRematch(): void {
    if (this.iWantRematch) return;
    this.iWantRematch = true;
    this.transport.say({ type: 'rematch', round: this.round + 1 });
    this.maybeRematch();
    this.report();
  }

  stop(): void {
    cancelAnimationFrame(this.raf);
    window.clearInterval(this.heartbeat);
    document.removeEventListener('visibilitychange', this.onVisibility);
    this.online.free();
  }

  private readonly frame = (): void => {
    this.raf = requestAnimationFrame(this.frame);
    const now = performance.now();
    // After our own nap the friend's packets are still queued behind this frame.
    if (now - this.lastFrame > 1000) this.lastHeard = now;
    this.lastFrame = now;
    if (now - this.lastHeard > (this.friendAway ? AWAY_SILENCE_MS : SILENCE_MS)) {
      this.view.end('lost');
      return;
    }

    const pressed = readButtons();
    this.online.advance(now * 1000, pressed);
    for (let out = this.online.outgoing(now * 1000); out; out = this.online.outgoing(now * 1000)) {
      this.transport.send(this.round & 0xff, out);
    }
    this.arena.draw(this.online.view(), { correction: this.online.correction(), you: this.you, pressed });
    drawStrip(this.view.strip, this.online.strip());
    if (now - this.lastStatus > STATUS_EVERY_MS) this.report();
  };

  // Browsers stop drawing hidden tabs, so the match pauses. Say so, and keep the friend's timeout at bay.
  private readonly onVisibility = (): void => {
    const away = document.hidden;
    window.clearInterval(this.heartbeat);
    this.transport.say({ type: 'away', away });
    if (away) {
      this.heartbeat = window.setInterval(() => this.transport.say({ type: 'away', away: true }), 1000);
    }
  };

  private applyLag(ms: number): void {
    this.lagMs = ms;
    this.online.set_net(ms, ms * 0.1, ms > 0 ? 0.02 : 0, 0);
  }

  private maybeRematch(): void {
    if (!this.iWantRematch || !this.friendWantsRematch) return;
    this.round += 1;
    this.iWantRematch = false;
    this.friendWantsRematch = false;
    this.online.free();
    this.online = new Online(this.you);
    this.applyLag(this.lagMs);
  }

  private report(): void {
    this.lastStatus = performance.now();
    const s = this.online.stats();
    this.view.update({
      running: this.online.running(),
      friendAway: this.friendAway,
      rematch: this.friendWantsRematch ? 'offered' : this.iWantRematch ? 'asked' : 'none',
      lagMs: this.lagMs,
      frame: this.online.view()[FRAME]!,
      inputLagMs: s[Stat.inputLag]!,
      fps: s[Stat.fps]!,
      rollbacks: s[Stat.rollbacks]!,
      pingMs: s[PING]!,
      desync: s[DESYNC]!,
      checks: s[CHECKS]!,
    });
  }
}
