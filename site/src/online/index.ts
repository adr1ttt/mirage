import './online.css';
import { Match, type EndReason, type MatchStatus } from './match';
import { inviteFromHash, inviteLink, SignalError } from './signal';
import { Transport, webrtcAvailable } from './transport';

type State = 'idle' | 'preparing' | 'invite' | 'reply' | 'connecting' | 'playing' | 'ended';

const BLOCKED =
  'The two computers could not reach each other. Some strict networks, often at schools, offices and on mobile data, ' +
  'block direct connections, and there is no relay server to fall back on. Try again from a different network.';

const ENDED: Record<EndReason, string> = {
  blocked: BLOCKED,
  left: 'Your friend left the match.',
  lost: 'The connection to your friend was lost.',
};

const TEMPLATE = `
  <p class="online-error" data-ref="error" role="alert"></p>
  <div data-when="idle ended">
    <p class="online-notice" data-ref="notice" role="status"></p>
    <p>Play a friend directly, browser to browser. You send them a link, they send you back a code, and the match starts.</p>
    <button class="btn" data-ref="create" type="button">Create a match</button>
    <form class="online-row" data-ref="joinForm">
      <label for="online-join">Got an invite? Open the link, or paste it here</label>
      <input id="online-join" data-ref="joinInput" type="text" autocomplete="off" spellcheck="false">
      <button class="btn ghost" type="submit">Join</button>
    </form>
  </div>

  <p data-when="preparing" role="status">Finding out how your friend can reach this computer. This takes a few seconds.</p>

  <div data-when="invite">
    <div class="online-row">
      <label for="online-link">1. Send this link to your friend</label>
      <input id="online-link" data-ref="link" type="text" readonly>
      <button class="btn" data-ref="copyLink" type="button">Copy link</button>
    </div>
    <form class="online-row" data-ref="replyForm">
      <label for="online-reply">2. Paste the code they send back</label>
      <input id="online-reply" data-ref="replyInput" type="text" autocomplete="off" spellcheck="false">
      <button class="btn" type="submit">Start match</button>
    </form>
    <p class="online-hint">Keep this tab open while you wait. The link stops working if you close it.</p>
  </div>

  <div data-when="reply">
    <div class="online-row">
      <label for="online-code">Send this code back to your friend</label>
      <input id="online-code" data-ref="code" type="text" readonly>
      <button class="btn" data-ref="copyCode" type="button">Copy code</button>
    </div>
    <p class="online-hint">The match starts by itself once they paste it, so keep this tab open. If nothing happens within
      half a minute of that, one of your networks is probably blocking direct connections.</p>
  </div>

  <p data-when="connecting" role="status">Connecting to your friend. This can take up to half a minute.</p>

  <div data-when="playing">
    <p data-ref="status" role="status"></p>
    <div class="online-table">
      <canvas class="rink" data-ref="rink" role="img" aria-label="Your match"></canvas>
      <canvas class="strip" data-ref="strip" role="img" aria-label="Timeline of the last two seconds"></canvas>
      <dl class="figures">
        <div><dt>Ping</dt><dd data-ref="ping"></dd></div>
        <div><dt>Input lag</dt><dd data-ref="inputLag"></dd></div>
        <div><dt>Frame rate</dt><dd data-ref="fps"></dd></div>
        <div><dt>Rollbacks</dt><dd data-ref="rollbacks"></dd></div>
      </dl>
    </div>
    <div class="slider online-lag">
      <label for="online-lag">Add fake lag for both of you</label>
      <output data-ref="lagText" for="online-lag"></output>
      <input id="online-lag" data-ref="lag" type="range" min="0" max="300" step="10" value="0">
    </div>
    <p class="online-hint online-keys">Move with <kbd>W</kbd><kbd>A</kbd><kbd>S</kbd><kbd>D</kbd> or arrows, dash with
      <kbd>Space</kbd>, kick with <kbd>J</kbd> or <kbd>Shift</kbd>.</p>
  </div>

  <div class="online-actions" data-when="preparing invite reply connecting playing">
    <button class="btn ghost" data-when="playing" data-ref="rematch" type="button">Rematch</button>
    <button class="btn ghost" data-ref="leave" type="button"></button>
  </div>
`;

export function mountOnline(root: HTMLElement): void {
  root.classList.add('online');
  if (!webrtcAvailable()) {
    root.dataset.state = 'unavailable';
    root.textContent = 'Playing a friend needs a direct browser connection, which is not available on this page.';
    return;
  }
  root.innerHTML = TEMPLATE;
  const ref = <T extends HTMLElement>(name: string): T => root.querySelector<T>(`[data-ref="${name}"]`)!;
  const input = (name: string) => ref<HTMLInputElement>(name);

  let transport: Transport | null = null;
  let match: Match | null = null;

  function show(state: State): void {
    root.dataset.state = state;
    for (const el of root.querySelectorAll<HTMLElement>('[data-when]')) {
      el.hidden = !el.dataset.when!.split(' ').includes(state);
    }
    ref('leave').textContent = state === 'playing' ? 'Leave match' : 'Cancel';
    setError('');
  }

  function setError(message: string): void {
    ref('error').textContent = message;
    ref('error').hidden = message === '';
  }

  /** Drops whatever is going on and returns to the start, optionally saying why. */
  function reset(notice = ''): void {
    match?.stop();
    match = null;
    transport?.close();
    transport = null;
    delete root.dataset.invite;
    delete root.dataset.reply;
    input('joinInput').value = '';
    input('replyInput').value = '';
    ref('notice').textContent = notice;
    ref('notice').hidden = notice === '';
    if (inviteFromHash(location.hash)) history.replaceState(null, '', location.pathname + location.search);
    show(notice === '' ? 'idle' : 'ended');
  }

  function connect(you: 0 | 1): Transport {
    const created: Transport = new Transport({
      open: () => startMatch(created, you),
      packet: (round, bytes) => match?.packet(round, bytes),
      control: (message) => match?.control(message),
      closed: (reason) => reset(ENDED[reason]),
    });
    transport = created;
    return created;
  }

  async function host(): Promise<void> {
    show('preparing');
    const mine = connect(0);
    try {
      const link = inviteLink(await mine.invite());
      if (transport !== mine) return;
      input('link').value = link;
      root.dataset.invite = link;
      show('invite');
    } catch (error) {
      if (transport === mine) reset(explain(error));
    }
  }

  async function join(invite: string): Promise<void> {
    show('preparing');
    const mine = connect(1);
    try {
      const code = await mine.join(invite);
      if (transport !== mine) return;
      input('code').value = code;
      root.dataset.reply = code;
      show('reply');
    } catch (error) {
      if (transport === mine) reset(explain(error));
    }
  }

  async function acceptReply(): Promise<void> {
    const mine = transport;
    if (!mine) return;
    show('connecting');
    try {
      await mine.acceptReply(input('replyInput').value);
    } catch (error) {
      if (transport !== mine) return;
      show('invite');
      setError(explain(error));
    }
  }

  function startMatch(connected: Transport, you: 0 | 1): void {
    // The section has to be visible first, or the canvas would measure itself as empty.
    show('playing');
    input('lag').value = '0';
    match = new Match(connected, you, {
      rink: ref<HTMLCanvasElement>('rink'),
      strip: ref<HTMLCanvasElement>('strip'),
      update: (status) => showStatus(status, you),
      end: (reason) => reset(ENDED[reason]),
    });
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    ref('rink').scrollIntoView({ block: 'center' });
  }

  function showStatus(s: MatchStatus, you: 0 | 1): void {
    const colour = you === 0 ? 'You are red and attack the right goal.' : 'You are blue and attack the left goal.';
    let text = colour;
    if (s.desync >= 0) text = `The two games stopped matching at frame ${s.desync}. A rematch starts them level again.`;
    else if (s.friendAway) text = 'Your friend switched to another tab. The match goes on when they are back.';
    else if (!s.running) text = 'Connected. Getting the two games in step.';
    else if (s.rematch === 'offered') text = `Your friend wants a rematch. ${colour}`;
    setText('status', text);
    setText('rematch', { none: 'Rematch', asked: 'Waiting for your friend', offered: 'Accept rematch' }[s.rematch]);
    setText('ping', `${Math.round(s.pingMs)} ms`);
    setText('inputLag', `${Math.round(s.inputLagMs)} ms`);
    setText('rollbacks', String(s.rollbacks));
    setText('fps', `${Math.round(s.fps)} fps`);
    setText('lagText', s.lagMs > 0 ? `${s.lagMs} ms, 2% loss` : 'none');
    input('lag').value = String(s.lagMs);
    input('lag').style.setProperty('--fill', `${s.lagMs / 3}%`);

    root.dataset.frame = String(s.frame);
    root.dataset.checks = String(s.checks);
    root.dataset.desync = String(s.desync);
    root.dataset.rollbacks = String(s.rollbacks);
    root.dataset.ping = String(s.pingMs);
  }

  // Rewriting the same words would make screen readers repeat the live region.
  function setText(name: string, text: string): void {
    const el = ref(name);
    if (el.textContent !== text) el.textContent = text;
  }

  async function copy(button: HTMLElement, field: HTMLInputElement): Promise<void> {
    const label = button.textContent;
    field.select();
    try {
      await navigator.clipboard.writeText(field.value);
      setError('');
      button.textContent = 'Copied';
      window.setTimeout(() => (button.textContent = label), 1500);
    } catch {
      setError('Your browser blocked copying. The text is selected, so you can copy it yourself.');
    }
  }

  function joinFromHash(): void {
    const invite = inviteFromHash(location.hash);
    if (!invite || match) return;
    transport?.close();
    root.scrollIntoView({ block: 'center' });
    void join(invite);
  }

  ref('create').addEventListener('click', () => void host());
  ref('leave').addEventListener('click', () => reset());
  ref('rematch').addEventListener('click', () => {
    match?.askRematch();
    ref('rematch').blur();
  });
  ref('copyLink').addEventListener('click', () => void copy(ref('copyLink'), input('link')));
  ref('copyCode').addEventListener('click', () => void copy(ref('copyCode'), input('code')));
  input('lag').addEventListener('input', () => match?.setLag(input('lag').valueAsNumber));
  // Used controls let go of the focus, so that space and the arrow keys go back to the game.
  input('lag').addEventListener('pointerup', () => input('lag').blur());
  ref('joinForm').addEventListener('submit', (e) => {
    e.preventDefault();
    void join(input('joinInput').value);
  });
  ref('replyForm').addEventListener('submit', (e) => {
    e.preventDefault();
    void acceptReply();
  });
  window.addEventListener('hashchange', joinFromHash);
  window.addEventListener('pagehide', () => transport?.close());

  show('idle');
  ref('notice').hidden = true;
  joinFromHash();
}

function explain(error: unknown): string {
  if (error instanceof SignalError) return error.message;
  return 'Your browser could not set up the connection. Reload the page and try again.';
}
