// GitHub, feeds and calendar rows are buttons that ask the agent to open the item on the PC (`link.open`).
// The phone sends the topic and the item id. It never sends or follows a URL.
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { preloadWidgets, settled, snap } from './harness';
import { answer, cfg, cleanAll, flushSync, show } from './ext-test-kit';
import { rowsThatFit, toRow, githubRows } from './integrations';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

const big = { x: 0, y: 0, w: 6, h: 6 };
const soon = (): string => new Date(Date.now() + 3 * 3600_000).toISOString();
const later = (): string => new Date(Date.now() + 4 * 3600_000).toISOString();

const GITHUB = {
  ok: true,
  review_requests: [{ id: 'pr1', repo: 'o/r', number: 42, title: 'Fix it', author: 'ann', url: 'https://github.com/o/r/pull/42' }],
  my_prs: [{ repo: 'o/r', number: 7, title: 'No id here' }],
  ci: [{ id: 'ci1', repo: 'o/r', workflow: 'CI', branch: 'main', state: 'failing', url: 'https://github.com/o/r/actions/runs/1' }]
};

describe('github rows', () => {
  it('are 44 px buttons that send link.open with the topic and id, never a URL', async () => {
    const w = await show(cfg('github', {}, big));
    snap(w.ws, 'github.state', GITHUB);
    await settled();
    const btn = w.q<HTMLButtonElement>('button[aria-label="Open on the PC: Fix it"]')!;
    expect(btn).not.toBeNull();
    expect(btn.type).toBe('button');
    btn.click();
    await settled();
    const sent = w.ws.last('act');
    expect(sent).toMatchObject({ action: 'link.open', args: { topic: 'github.state', id: 'pr1' } });
    expect(JSON.stringify(sent)).not.toMatch(/https?:|javascript:/);
  });

  it('show pending while the PC answers, then settle with no error', async () => {
    const w = await show(cfg('github', {}, big));
    snap(w.ws, 'github.state', GITHUB);
    await settled();
    const btn = w.q<HTMLButtonElement>('button[aria-label="Open on the PC: Fix it"]')!;
    btn.click();
    flushSync();
    expect(btn.getAttribute('aria-busy')).toBe('true');
    expect(btn.dataset.phase).toBe('pending');
    // A second tap while pending sends nothing new.
    const count = w.ws.sent.filter((m) => m.t === 'act').length;
    btn.click();
    flushSync();
    expect(w.ws.sent.filter((m) => m.t === 'act').length).toBe(count);
    answer(w.ws, { ok: true });
    await settled();
    expect(btn.getAttribute('aria-busy')).toBeNull();
    expect(w.q('[role="alert"]')).toBeNull();
  });

  it('say why it failed, in words', async () => {
    const w = await show(cfg('github', {}, big));
    snap(w.ws, 'github.state', GITHUB);
    await settled();
    w.q<HTMLButtonElement>('button[aria-label="Open on the PC: Fix it"]')!.click();
    await settled();
    answer(w.ws, { ok: false, error: { code: 'not_available', message: 'The PC has no browser.' } });
    await settled();
    expect(w.q('[role="alert"]')?.textContent).toBe('Could not open on the PC: The PC has no browser.');
    expect(w.q<HTMLButtonElement>('button[aria-label="Open on the PC: Fix it"]')!.dataset.phase).toBe('error');
  });

  it('are plain text when the agent gave the item no id', async () => {
    const w = await show(cfg('github', {}, big));
    snap(w.ws, 'github.state', GITHUB);
    await settled();
    expect(w.text()).toContain('No id here');
    expect(w.q('button[aria-label="Open on the PC: No id here"]')).toBeNull();
  });
});

describe('feeds rows', () => {
  const feeds = {
    ok: true,
    feeds: [{ id: 'f1', title: 'Blog', ok: true }],
    items: [
      { id: 'i1', feed: 'f1', title: 'First post', link: 'https://example.com/1', published: new Date(Date.now() - 120_000).toISOString() },
      { feed: 'f1', title: 'Old item without id', link: 'https://example.com/2' }
    ]
  };

  it('send link.open with the feed topic and the item id', async () => {
    const w = await show(cfg('feeds', {}, big));
    snap(w.ws, 'feeds.items', feeds);
    await settled();
    w.q<HTMLButtonElement>('button[aria-label="Open on the PC: First post"]')!.click();
    await settled();
    const sent = w.ws.last('act');
    expect(sent).toMatchObject({ action: 'link.open', args: { topic: 'feeds.items', id: 'i1' } });
    expect(JSON.stringify(sent)).not.toContain('example.com');
    answer(w.ws, { ok: false, error: { code: 'invalid_args', message: 'Unknown item.' } });
    await settled();
    expect(w.q('[role="alert"]')?.textContent).toBe('Could not open on the PC: Unknown item.');
    expect(w.text()).toContain('Old item without id');
    expect(w.q('button[aria-label="Open on the PC: Old item without id"]')).toBeNull();
  });
});

describe('calendar rows', () => {
  it('send the event uid as the id', async () => {
    const w = await show(cfg('calendar', {}, big));
    snap(w.ws, 'calendar.agenda', { ok: true, days: [{ date: '2023-11-14', events: [{ uid: 'a1', title: 'Standup', all_day: false, start: soon(), end: later() }] }] });
    await settled();
    w.q<HTMLButtonElement>('button[aria-label="Open on the PC: Standup"]')!.click();
    await settled();
    expect(w.ws.last('act')).toMatchObject({ action: 'link.open', args: { topic: 'calendar.agenda', id: 'a1' } });
  });
});

describe('helpers', () => {
  it('rowsThatFit leaves room for 44 px buttons', () => {
    expect(rowsThatFit(1, 64)).toBe(1);
    expect(rowsThatFit(4, 64)).toBe(3);
    expect(rowsThatFit(6, 64)).toBe(6);
  });

  it('rows carry the agent id and null when it is missing', () => {
    const rows = githubRows(GITHUB as never);
    expect(rows.find((r) => r.title === 'Fix it')?.linkId).toBe('pr1');
    expect(rows.find((r) => r.title === 'No id here')?.linkId).toBeNull();
    expect(toRow({ uid: 'u', title: 't', start: new Date().toISOString() })?.linkId).toBe('u');
  });
});
