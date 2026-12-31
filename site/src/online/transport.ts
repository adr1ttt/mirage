import { decodeSignal, encodeSignal, fromSdp, SignalError, toIceCandidates, toSdp } from './signal';

const ICE_SERVERS = [{ urls: 'stun:stun.l.google.com:19302' }];
const GATHER_TIMEOUT_MS = 4000;
const CONNECT_TIMEOUT_MS = 30_000;
const REPING_MS = 5000;
/** Past this the network is not keeping up, and a late packet is worth less than no packet. */
const MAX_BUFFERED = 32 * 1024;

/** Small messages that must arrive, on their own reliable channel next to the lossy game one. */
export type Control =
  | { type: 'bye' }
  | { type: 'away'; away: boolean }
  | { type: 'lag'; ms: number }
  | { type: 'rematch'; round: number };

export interface TransportEvents {
  open(): void;
  packet(round: number, bytes: Uint8Array): void;
  control(message: Control): void;
  /** `blocked`: never got through. `left`: the friend said goodbye. `lost`: the link died. */
  closed(reason: 'blocked' | 'left' | 'lost'): void;
}

export function webrtcAvailable(): boolean {
  if (typeof RTCPeerConnection === 'undefined' || typeof CompressionStream === 'undefined') return false;
  try {
    new RTCPeerConnection().close();
    return true;
  } catch {
    return false;
  }
}

export class Transport {
  private readonly pc = new RTCPeerConnection({ iceServers: ICE_SERVERS });
  // Both sides create both channels with fixed ids, so neither has to wait for the other to announce them.
  private readonly game = this.pc.createDataChannel('game', {
    negotiated: true,
    id: 0,
    ordered: false,
    maxRetransmits: 0,
  });
  private readonly control = this.pc.createDataChannel('control', { negotiated: true, id: 1 });
  private opened = false;
  private closed = false;
  private inviteUfrag = '';
  private connectTimer = 0;
  private repingTimer = 0;

  constructor(private readonly events: TransportEvents) {
    this.game.binaryType = 'arraybuffer';
    this.game.onmessage = (e: MessageEvent<unknown>) => {
      if (!(e.data instanceof ArrayBuffer) || e.data.byteLength < 2) return;
      const bytes = new Uint8Array(e.data);
      events.packet(bytes[0]!, bytes.subarray(1));
    };
    this.control.onmessage = (e: MessageEvent<unknown>) => {
      const message = parseControl(e.data);
      if (message?.type === 'bye') this.finish('left');
      else if (message) events.control(message);
    };
    for (const channel of [this.game, this.control]) {
      channel.onopen = () => this.maybeOpen();
      channel.onclose = () => this.finish('lost');
    }
    this.pc.onconnectionstatechange = () => {
      if (this.opened && this.pc.connectionState === 'failed') this.finish('lost');
    };
  }

  /** Host, step 1: the code to send to a friend. */
  async invite(): Promise<string> {
    await this.pc.setLocalDescription(await this.pc.createOffer());
    const signal = fromSdp(await this.gatheredSdp(), 'offer');
    this.inviteUfrag = signal.ufrag;
    return encodeSignal(signal);
  }

  /** Host, step 2: the friend's reply. Safe to call again if the code was no good. */
  async acceptReply(text: string): Promise<void> {
    const reply = await decodeSignal(text, 'answer');
    if (reply.replyTo !== this.inviteUfrag) {
      throw new SignalError(
        'This code answers a different invite. Send your friend the link above and ask for a new code.',
      );
    }
    await this.pc.setRemoteDescription({ type: 'answer', sdp: toSdp(reply) });
    await this.addCandidates(toIceCandidates(reply));
    this.connectTimer = window.setTimeout(() => this.finish('blocked'), CONNECT_TIMEOUT_MS);
  }

  /** Friend: reads an invite and returns the code to send back. */
  async join(text: string): Promise<string> {
    const invite = await decodeSignal(text, 'offer');
    await this.pc.setRemoteDescription({ type: 'offer', sdp: toSdp(invite) });
    await this.pc.setLocalDescription(await this.pc.createAnswer());
    const reply = fromSdp(await this.gatheredSdp(), 'answer', invite.ufrag);

    // The host may take minutes to paste the reply, long after the browser has given up on the
    // addresses it was told to try. Naming them again restarts the attempts, which also keeps our
    // router's door open for the host's first packet.
    const candidates = toIceCandidates(invite);
    await this.addCandidates(candidates);
    this.repingTimer = window.setInterval(() => void this.addCandidates(candidates), REPING_MS);
    return encodeSignal(reply);
  }

  send(round: number, bytes: Uint8Array): void {
    if (this.game.readyState !== 'open' || this.game.bufferedAmount > MAX_BUFFERED) return;
    const framed = new Uint8Array(bytes.length + 1);
    framed[0] = round;
    framed.set(bytes, 1);
    this.game.send(framed);
  }

  say(message: Control): void {
    if (this.control.readyState === 'open') this.control.send(JSON.stringify(message));
  }

  /** Hangs up on purpose. No `closed` event follows. */
  close(): void {
    if (this.closed) return;
    this.say({ type: 'bye' });
    this.shutDown();
  }

  private maybeOpen(): void {
    if (this.closed || this.opened) return;
    if (this.game.readyState !== 'open' || this.control.readyState !== 'open') return;
    this.opened = true;
    this.stopTimers();
    this.events.open();
  }

  private finish(reason: 'blocked' | 'left' | 'lost'): void {
    if (this.closed) return;
    this.shutDown();
    this.events.closed(reason);
  }

  private shutDown(): void {
    this.closed = true;
    this.stopTimers();
    // Closing the connection right away would throw out a goodbye that is still queued.
    window.setTimeout(() => this.pc.close(), 200);
  }

  private stopTimers(): void {
    window.clearTimeout(this.connectTimer);
    window.clearInterval(this.repingTimer);
  }

  private async addCandidates(candidates: RTCIceCandidateInit[]): Promise<void> {
    for (const candidate of candidates) {
      // One unusable address (say, IPv6 on a machine without it) must not sink the others.
      if (!this.closed) await this.pc.addIceCandidate(candidate).catch(() => undefined);
    }
  }

  private async gatheredSdp(): Promise<string> {
    if (this.pc.iceGatheringState !== 'complete') {
      await new Promise<void>((resolve) => {
        const timer = window.setTimeout(resolve, GATHER_TIMEOUT_MS);
        this.pc.addEventListener('icegatheringstatechange', () => {
          if (this.pc.iceGatheringState !== 'complete') return;
          window.clearTimeout(timer);
          resolve();
        });
      });
    }
    const sdp = this.pc.localDescription?.sdp ?? '';
    if (!sdp.includes('a=candidate:')) {
      throw new SignalError('Your browser would not share a network address, so a direct connection is not possible here.');
    }
    return sdp;
  }
}

function parseControl(data: unknown): Control | null {
  if (typeof data !== 'string' || data.length > 200) return null;
  let m: { type?: unknown; away?: unknown; ms?: unknown; round?: unknown } | null;
  try {
    m = JSON.parse(data) as typeof m;
  } catch {
    return null;
  }
  if (typeof m !== 'object' || m === null) return null;
  if (m.type === 'bye') return { type: 'bye' };
  if (m.type === 'away' && typeof m.away === 'boolean') return { type: 'away', away: m.away };
  if (m.type === 'lag' && typeof m.ms === 'number' && m.ms >= 0 && m.ms <= 1000) return { type: 'lag', ms: m.ms };
  if (m.type === 'rematch' && Number.isInteger(m.round)) return { type: 'rematch', round: m.round as number };
  return null;
}
