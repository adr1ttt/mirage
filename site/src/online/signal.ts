// Signalling without a server. WebRTC needs each side to see a short description of the other
// before they can connect, so the players carry those descriptions themselves: the host's travels
// in an invite link, the friend's comes back as a code to paste.
//
// Only the few fields that differ between two peers are sent. The SDP the browser wants is rebuilt
// from a template on arrival, so nothing a stranger pastes ever reaches the SDP parser unchecked.

const VERSION = 1;
const MAX_AGE_S = 12 * 3600;
const MAX_CODE_CHARS = 4096;
const MAX_JSON_BYTES = 8192;
const MAX_CANDIDATES = 24;

export type Kind = 'offer' | 'answer';

type CandidateType = 'host' | 'srflx' | 'prflx' | 'relay';

export interface Candidate {
  type: CandidateType;
  address: string;
  port: number;
  priority: number;
}

export interface Signal {
  kind: Kind;
  /** Seconds since the epoch. */
  created: number;
  ufrag: string;
  pwd: string;
  /** SHA-256 of the peer's DTLS certificate, as lowercase hex. */
  fingerprint: string;
  candidates: Candidate[];
  /** On an answer: the ufrag of the offer it replies to. */
  replyTo: string;
}

/** An error whose message is written for the player, not for a developer. */
export class SignalError extends Error {}

const DAMAGED: Record<Kind, string> = {
  offer: 'This invite is damaged or incomplete. Ask your friend to copy the whole link and send it again.',
  answer: 'This code is damaged or incomplete. Ask your friend to copy the whole code and send it again.',
};

export async function encodeSignal(signal: Signal): Promise<string> {
  const compact = [
    VERSION,
    signal.kind === 'offer' ? 0 : 1,
    signal.created,
    signal.ufrag,
    signal.pwd,
    signal.fingerprint,
    signal.candidates.map((c) => [c.type, c.address, c.port, c.priority]),
    signal.replyTo,
  ];
  const json = new TextEncoder().encode(JSON.stringify(compact));
  // zlib rather than raw deflate: its checksum is what catches a mistyped or clipped code.
  const packed = await pipe(json, new CompressionStream('deflate'), MAX_JSON_BYTES);
  return toBase64Url(packed);
}

/** Reads a pasted code or a whole invite link. Throws SignalError with a message to show. */
export async function decodeSignal(
  text: string,
  expected: Kind,
  now = Date.now() / 1000,
): Promise<Signal> {
  const code = extractCode(text);
  if (code === '') {
    throw new SignalError(
      expected === 'offer' ? 'Paste the invite link first.' : 'Paste the code your friend sent back.',
    );
  }
  let fields: unknown;
  try {
    if (code.length > MAX_CODE_CHARS) throw new Error('too long');
    const json = await pipe(fromBase64Url(code), new DecompressionStream('deflate'), MAX_JSON_BYTES);
    fields = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(json));
  } catch {
    throw new SignalError(DAMAGED[expected]);
  }

  if (Array.isArray(fields) && typeof fields[0] === 'number' && fields[0] !== VERSION) {
    throw new SignalError(
      'This was made by a different version of the page. Both of you should reload and start again.',
    );
  }
  const signal = parseFields(fields);
  if (!signal) throw new SignalError(DAMAGED[expected]);
  if (signal.kind !== expected) {
    throw new SignalError(
      expected === 'answer'
        ? 'That is an invite link, not a reply. Send the link to your friend, then paste the code they send back.'
        : 'That is a reply code, not an invite. It goes to the person who created the match.',
    );
  }
  if (now - signal.created > MAX_AGE_S) {
    throw new SignalError(
      expected === 'offer'
        ? 'This invite is more than 12 hours old. Ask your friend for a new one.'
        : 'This code is more than 12 hours old. Create a new match and send a new link.',
    );
  }
  return signal;
}

export function inviteLink(code: string): string {
  const url = new URL(location.href);
  url.hash = `join=${code}`;
  return url.href;
}

/** The invite in a URL hash, or null when the page was opened normally. */
export function inviteFromHash(hash: string): string | null {
  const match = /^#join=(.+)$/.exec(hash);
  return match ? match[1]! : null;
}

export function fromSdp(sdp: string, kind: Kind, replyTo = ''): Signal {
  const attribute = (name: string): string => {
    const match = new RegExp(`^a=${name}:(.+?)\\s*$`, 'm').exec(sdp);
    if (!match) throw new Error(`SDP has no ${name}`);
    return match[1]!;
  };
  const candidates: Candidate[] = [];
  for (const [, line] of sdp.matchAll(/^a=candidate:(.+?)\s*$/gm)) {
    const [, component, protocol, priority, address, port, , type] = line!.split(' ');
    if (component !== '1' || protocol?.toLowerCase() !== 'udp') continue;
    const candidate = parseCandidate([type, address, Number(port), Number(priority)]);
    if (candidate && candidates.length < MAX_CANDIDATES) candidates.push(candidate);
  }
  return {
    kind,
    created: Math.floor(Date.now() / 1000),
    ufrag: attribute('ice-ufrag'),
    pwd: attribute('ice-pwd'),
    fingerprint: attribute('fingerprint').replace(/^sha-256 /i, '').replaceAll(':', '').toLowerCase(),
    candidates,
    replyTo,
  };
}

/** Everything but the candidates, which the transport adds one by one. */
export function toSdp(signal: Signal): string {
  const fingerprint = signal.fingerprint.toUpperCase().match(/../g)!.join(':');
  return [
    'v=0',
    'o=- 1 1 IN IP4 127.0.0.1',
    's=-',
    't=0 0',
    'a=group:BUNDLE 0',
    'm=application 9 UDP/DTLS/SCTP webrtc-datachannel',
    'c=IN IP4 0.0.0.0',
    'a=mid:0',
    `a=ice-ufrag:${signal.ufrag}`,
    `a=ice-pwd:${signal.pwd}`,
    'a=ice-options:trickle',
    `a=fingerprint:sha-256 ${fingerprint}`,
    `a=setup:${signal.kind === 'offer' ? 'actpass' : 'active'}`,
    'a=sctp-port:5000',
    'a=max-message-size:262144',
    '',
  ].join('\r\n');
}

export function toIceCandidates(signal: Signal): RTCIceCandidateInit[] {
  return signal.candidates.map((c, i) => {
    const related = c.type === 'host' ? '' : ' raddr 0.0.0.0 rport 0';
    return {
      sdpMid: '0',
      sdpMLineIndex: 0,
      candidate: `candidate:${i + 1} 1 udp ${c.priority} ${c.address} ${c.port} typ ${c.type}${related}`,
    };
  });
}

// Chat apps wrap long lines and people paste whole messages, so be forgiving about what surrounds a code.
function extractCode(text: string): string {
  const joined = text.slice(0, MAX_CODE_CHARS * 2).replace(/\s+/g, '');
  const link = joined.lastIndexOf('#join=');
  return link >= 0 ? joined.slice(link + '#join='.length) : joined;
}

function parseFields(fields: unknown): Signal | null {
  if (!Array.isArray(fields) || fields.length !== 8) return null;
  const [, kind, created, ufrag, pwd, fingerprint, list, replyTo] = fields as unknown[];
  const iceChars = /^[A-Za-z0-9+/_-]+$/;
  const ok =
    (kind === 0 || kind === 1) &&
    Number.isSafeInteger(created) &&
    typeof ufrag === 'string' && ufrag.length >= 4 && ufrag.length <= 256 && iceChars.test(ufrag) &&
    typeof pwd === 'string' && pwd.length >= 22 && pwd.length <= 256 && iceChars.test(pwd) &&
    typeof fingerprint === 'string' && /^[0-9a-f]{64}$/.test(fingerprint) &&
    typeof replyTo === 'string' && replyTo.length <= 256 &&
    Array.isArray(list) && list.length > 0 && list.length <= MAX_CANDIDATES;
  if (!ok) return null;

  const candidates = list.map(parseCandidate);
  if (candidates.some((c) => c === null)) return null;
  return {
    kind: kind === 0 ? 'offer' : 'answer',
    created: created as number,
    ufrag,
    pwd,
    fingerprint,
    candidates: candidates as Candidate[],
    replyTo,
  };
}

function parseCandidate(value: unknown): Candidate | null {
  if (!Array.isArray(value)) return null;
  const [type, address, port, priority] = value as unknown[];
  if (type !== 'host' && type !== 'srflx' && type !== 'prflx' && type !== 'relay') return null;
  // IPv4, IPv6 or the random .local name browsers use to hide a private address.
  if (typeof address !== 'string' || !/^[0-9A-Za-z.:-]{2,64}$/.test(address)) return null;
  if (!Number.isInteger(port) || (port as number) < 1 || (port as number) > 65535) return null;
  if (!Number.isInteger(priority) || (priority as number) < 0 || (priority as number) > 0xffffffff) return null;
  return { type, address, port: port as number, priority: priority as number };
}

/** Runs bytes through a (de)compression stream, giving up as soon as the output passes `limit`. */
async function pipe(
  input: Uint8Array<ArrayBuffer>,
  stream: CompressionStream | DecompressionStream,
  limit: number,
): Promise<Uint8Array<ArrayBuffer>> {
  const reader = new Blob([input]).stream().pipeThrough(stream).getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.length;
    if (size > limit) {
      void reader.cancel().catch(() => undefined);
      throw new Error('output too large');
    }
    chunks.push(value);
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.length;
  }
  return out;
}

function toBase64Url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes))
    .replaceAll('+', '-')
    .replaceAll('/', '_')
    .replaceAll('=', '');
}

function fromBase64Url(text: string): Uint8Array<ArrayBuffer> {
  if (!/^[A-Za-z0-9_-]+$/.test(text)) throw new Error('not base64url');
  return Uint8Array.from(atob(text.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));
}
