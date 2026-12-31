// Plays a real online match between two browser pages, over WebRTC, with fake lag on.
//
// Playwright is not a dependency of the site. Install it in some other folder, build the site, then
// run this from that folder:
//
//   (cd site && npm run build)
//   cd /somewhere/else && npm i playwright && node /path/to/mirage/site/e2e/online.mjs
//
// Set SHOTS to a folder to keep screenshots.

import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { deflateSync } from 'node:zlib';
import { preview } from 'vite';

const { chromium } = createRequire(join(process.cwd(), 'noop.js'))('playwright');

const PLAY_MS = 25_000;
const LAG_MS = 120;
/** Longer than a browser keeps trying addresses, like a friend who is slow to paste the code. */
const SLOW_FRIEND_MS = 40_000;

const server = await preview({
  root: fileURLToPath(new URL('..', import.meta.url)),
  preview: { port: 0, host: '127.0.0.1' },
});
const base = server.resolvedUrls.local[0];
const browser = await chromium.launch({
  // Headless machines have no mDNS responder to look up the .local names that hide real addresses.
  args: ['--disable-features=WebRtcHideLocalIpsWithMdns'],
});

const problems = [];

async function openPage(name, url, options = {}) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, ...options });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push(`${name}: ${e.message}`));
  await page.goto(url);
  return page;
}

const root = (page) => page.locator('[data-state]').first();
const waitFor = (page, state, timeout = 15_000) =>
  page.locator(`[data-state="${state}"]`).waitFor({ timeout });
const read = (page) => root(page).evaluate((el) => ({ ...el.dataset }));
const shot = async (page, name) => {
  if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, `${name}.png`) });
};

async function connect(host, friendOptions, pause = 0) {
  await host.getByRole('button', { name: 'Create a match' }).click();
  await waitFor(host, 'invite');
  const { invite } = await read(host);
  const friend = await openPage('friend', invite, friendOptions);
  await waitFor(friend, 'reply');
  const { reply } = await read(friend);
  await sleep(pause);
  await host.getByLabel('Paste the code they send back').fill(reply);
  await host.getByRole('button', { name: 'Start match' }).click();
  await Promise.all([waitFor(host, 'playing'), waitFor(friend, 'playing')]);
  return { friend, invite, reply };
}

async function mash(page, keys, until) {
  for (let i = 0; Date.now() < until; i++) {
    const key = keys[i % keys.length];
    await page.keyboard.down(key);
    await sleep(120 + ((i * 97) % 260));
    await page.keyboard.up(key);
  }
}

async function badCodesAreExplained(host) {
  await host.getByRole('button', { name: 'Create a match' }).click();
  await waitFor(host, 'invite');
  await shot(host, 'invite');
  const { invite } = await read(host);
  const pack = (value) => deflateSync(value).toString('base64url');
  const cases = [
    ['', /Paste the code/],
    ['hello there', /damaged/],
    [invite, /invite link, not a reply/],
    [pack(Buffer.alloc(3_000_000)), /damaged/],
    [pack('[1,1,"x"]'), /damaged/],
    [pack('[2]'), /different version/],
  ];
  for (const [text, message] of cases) {
    await host.getByLabel('Paste the code they send back').fill(text);
    await host.getByRole('button', { name: 'Start match' }).click();
    await host.getByRole('alert').filter({ hasText: message }).waitFor({ timeout: 3000 });
  }
  await shot(host, 'bad-code');
  await host.getByRole('button', { name: 'Cancel' }).click();
  await waitFor(host, 'idle');
}

async function playAMatch(host) {
  const { friend, invite, reply } = await connect(host);
  console.log(`invite link ${invite.length} characters, reply code ${reply.length}`);
  await host.getByLabel('Add fake lag').fill(String(LAG_MS));
  await sleep(1000);

  const before = await Promise.all([read(host), read(friend)]);
  const start = Date.now();
  await Promise.all([
    mash(host, ['d', 's', 'd', 'Space', 'w', 'j', 'a'], start + PLAY_MS),
    mash(friend, ['ArrowLeft', 'ArrowUp', 'Space', 'ArrowLeft', 'ArrowDown', 'j', 'ArrowRight'], start + PLAY_MS),
    sleep(PLAY_MS / 2).then(() => Promise.all([shot(host, 'playing-host'), shot(friend, 'playing-friend')])),
  ]);
  const after = await Promise.all([read(host), read(friend)]);
  const seconds = (Date.now() - start) / 1000;

  for (const [i, name] of ['host', 'friend'].entries()) {
    const now = after[i];
    const perSecond = (now.frame - before[i].frame) / seconds;
    console.log(
      `${name}: ${perSecond.toFixed(1)} frames/s over ${seconds.toFixed(1)} s, ping ${Math.round(now.ping)} ms, ` +
        `${now.rollbacks} rollbacks, ${now.checks} checksums compared, desync ${now.desync}`,
    );
    assert.ok(perSecond > 55 && perSecond < 65, `${name} ran at ${perSecond} frames per second`);
    assert.ok(Number(now.ping) >= LAG_MS, `${name} does not feel the fake lag`);
    assert.ok(Number(now.rollbacks) > 0, `${name} never rolled back`);
    assert.ok(Number(now.checks) > 0, `${name} compared no checksums`);
    assert.equal(now.desync, '-1');
  }
  return friend;
}

async function rematchStartsOver(host, friend) {
  await host.getByRole('button', { name: 'Rematch' }).click();
  await friend.getByRole('button', { name: 'Accept rematch' }).click();
  await sleep(1500);
  for (const page of [host, friend]) {
    const { frame, desync } = await read(page);
    assert.ok(Number(frame) > 0 && Number(frame) < 300, `rematch is at frame ${frame}`);
    assert.equal(desync, '-1');
  }
  console.log('rematch: both sides restarted');
}

async function leavingIsNoticed(host, friend) {
  await friend.getByRole('button', { name: 'Leave match' }).click();
  await waitFor(friend, 'idle');
  await waitFor(host, 'ended', 3000);
  await host.getByText('Your friend left the match.').waitFor();
  await shot(host, 'friend-left');
  await friend.context().close();
  console.log('leaving: the other side was told');
}

async function unreachableFriend(host) {
  await host.getByRole('button', { name: 'Create a match' }).click();
  await waitFor(host, 'invite');
  const friend = await openPage('friend', (await read(host)).invite);
  await waitFor(friend, 'reply');
  const { reply } = await read(friend);
  await friend.context().close();
  await host.getByLabel('Paste the code they send back').fill(reply);
  await host.getByRole('button', { name: 'Start match' }).click();
  await waitFor(host, 'connecting');
  await host.getByText('there is no relay server').waitFor({ timeout: 40_000 });
  await shot(host, 'blocked');
  console.log('unreachable friend: explained');
}

async function slowPhoneFriend(host) {
  const phone = { viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true };
  const { friend } = await connect(host, phone, SLOW_FRIEND_MS);
  await sleep(2000);
  await shot(friend, 'phone');
  assert.ok(Number((await read(friend)).frame) > 60);
  const overflow = await friend.evaluate(() => document.documentElement.scrollWidth - innerWidth);
  assert.ok(overflow <= 0, `page is ${overflow}px too wide on a phone`);
  console.log(`slow friend: connected ${SLOW_FRIEND_MS / 1000} s after the reply was made`);

  // A crash or a dead network says no goodbye, so only the silence gives it away.
  const cdp = await friend.context().newCDPSession(friend);
  void cdp.send('Page.crash').catch(() => undefined);
  await waitFor(host, 'ended', 10_000);
  await host.getByText('The connection to your friend was lost.').waitFor();
  console.log('crashed friend: noticed from the silence');
}

try {
  const host = await openPage('host', base);
  await badCodesAreExplained(host);
  const friend = await playAMatch(host);
  await rematchStartsOver(host, friend);
  await leavingIsNoticed(host, friend);
  await unreachableFriend(host);
  await slowPhoneFriend(host);
  assert.deepEqual(problems, []);
  console.log('ok');
} finally {
  await browser.close();
  await new Promise((resolve) => server.httpServer.close(resolve));
}
