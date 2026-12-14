// Approval cards (M9.8): answers, the hold for high-risk requests, and the timeouts. The agent keeps the truth: it denies a request itself when
// the time is up and refuses an Allow of a high-risk request without a hold nonce.
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { preloadWidgets, settled, snap } from './harness';
import { answer, cfg, cleanAll, flushSync, show } from './ext-test-kit';
import { ANSWER, ANSWER_HIGH, deadline, isHigh, secondsLeft } from './approvals';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

const normal = { id: 'ap1', plugin: 'ai-claude-code', tool: 'Bash', title: 'Run npm test', risk: 'normal', holdRequired: false, createdAt: 1000, expiresAt: 61_000 };
const high = { id: 'ap2', plugin: 'ai-claude-code', tool: 'Bash', title: 'Delete the build folder', risk: 'high', holdRequired: true, detail: 'rm -rf <b>build</b>', createdAt: 1000, expiresAt: 61_000 };

describe('helpers', () => {
  it('treats either field as high risk', () => {
    expect(isHigh({ id: 'a', risk: 'high' })).toBe(true);
    expect(isHigh({ id: 'a', holdRequired: true })).toBe(true);
    expect(isHigh({ id: 'a', risk: 'normal', holdRequired: false })).toBe(false);
    expect(isHigh({ id: 'a' })).toBe(false);
  });

  it('counts the time to live from when the panel first saw the request, so a phone clock that is off does not matter', () => {
    expect(deadline({ id: 'a', createdAt: 1000, expiresAt: 61_000 }, 5_000_000)).toBe(5_060_000);
    expect(deadline({ id: 'a', expiresAt: 7000 }, 5_000_000)).toBe(7000);
    expect(deadline({ id: 'a', createdAt: 9000, expiresAt: 7000 }, 5_000_000)).toBe(7000);
    expect(deadline({ id: 'a' }, 5_000_000)).toBeNull();
  });

  it('rounds the seconds up and never goes below zero', () => {
    expect(secondsLeft(10_000, 9_001)).toBe(1);
    expect(secondsLeft(10_000, 20_000)).toBe(0);
    expect(secondsLeft(null, 0)).toBeNull();
  });

  it('uses the two action ids the agent registers', () => {
    expect([ANSWER, ANSWER_HIGH]).toEqual(['approval.answer', 'approval.answerHigh']);
  });
});

describe('approvals widget', () => {
  it('says when nothing waits, and subscribes to the approvals topic', async () => {
    const w = await show(cfg('approvals'));
    expect(JSON.stringify(w.ws.last('sub'))).toContain('"approvals"');
    snap(w.ws, 'approvals', { seq: 1, pending: [] });
    await settled();
    expect(w.text()).toContain('Nothing waiting for approval.');
    expect(w.deps.attention).not.toHaveBeenCalledWith('approvals-1', true);
  });

  it('shows who asks and what for, the detail as text, and a countdown to the automatic deny', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 2, pending: [high] });
    await settled();
    expect(w.text()).toContain('Delete the build folder');
    expect(w.text()).toContain('ai-claude-code: Bash');
    expect(w.text()).toContain('High risk');
    expect(w.text()).toContain('rm -rf <b>build</b>');
    expect(w.target.querySelector('b')).toBeNull();
    expect(w.text()).toMatch(/Denied in \d+/);
    expect(w.deps.attention).toHaveBeenCalledWith('approvals-1', true);
  });

  it('allows a normal request with one tap and denies with one tap', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [normal] });
    await settled();
    w.all('button').find((b) => b.textContent === 'Allow')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'approval.answer', args: { id: 'ap1', decision: 'allow' } });
    expect(w.text()).toContain('Allowed');
    expect(w.all('button').some((b) => b.textContent === 'Deny')).toBe(false);
    const d = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(d.ws, 'approvals', { seq: 1, pending: [normal] });
    await settled();
    d.all('button').find((b) => b.textContent === 'Deny')!.click();
    flushSync();
    expect(d.ws.last('act')).toMatchObject({ action: 'approval.answer', args: { id: 'ap1', decision: 'deny' } });
    expect(d.text()).toContain('Denied');
  });

  it('brings the buttons back and says why when the answer did not arrive', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [normal] });
    await settled();
    w.all('button').find((b) => b.textContent === 'Allow')!.click();
    flushSync();
    answer(w.ws, { ok: false, error: { code: 'not_available', message: 'This approval is not pending (it may have timed out).' } });
    await settled();
    expect(w.text()).toContain('Could not send the answer. This approval is not pending');
    expect(w.all('button').some((b) => b.textContent === 'Allow')).toBe(true);
  });

  it('shows no Allow button for a high-risk request, only a hold; a tap sends nothing', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [high] });
    await settled();
    expect(w.all('button').some((b) => b.textContent?.trim() === 'Allow')).toBe(false);
    const hold = w.q('button.hold')!;
    expect(hold.textContent?.trim()).toBe('Hold to allow');
    const before = w.ws.sent.filter((m) => m.t === 'act').length;
    hold.click();
    flushSync();
    expect(w.ws.sent.filter((m) => m.t === 'act')).toHaveLength(before);
  });

  it('asks the agent for a hold nonce, keeps holding, then answers with the dangerous action', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [high] });
    await settled();
    const hold = w.q('button.hold')!;
    hold.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'hold.begin', args: { action: 'approval.answerHigh' } });
    answer(w.ws, { ok: true, data: { nonce: 'n-1', minHoldMs: 100 } });
    // The hold lasts 900 ms. Answer as soon as the agent is asked, because a test session gives an action only 50 ms.
    const t0 = Date.now();
    while (w.ws.last('act')?.action !== 'approval.answerHigh' && Date.now() - t0 < 3000) await new Promise((r) => setTimeout(r, 5));
    expect(Date.now() - t0).toBeGreaterThan(700);
    expect(w.ws.last('act')).toMatchObject({ action: 'approval.answerHigh', args: { id: 'ap2', decision: 'allow', nonce: 'n-1' } });
    answer(w.ws, { ok: true });
    await settled();
    expect(w.text()).toContain('Allowed');
  }, 10_000);

  it('releasing early cancels the hold and sends no answer', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [high] });
    await settled();
    const hold = w.q('button.hold')!;
    hold.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    flushSync();
    answer(w.ws, { ok: true, data: { nonce: 'n-1', minHoldMs: 100 } });
    await settled();
    hold.dispatchEvent(new Event('pointerup', { bubbles: true }));
    await new Promise((r) => setTimeout(r, 1100));
    expect(w.ws.sent.some((m) => m.action === 'approval.answerHigh')).toBe(false);
  }, 10_000);

  it('lets Deny answer a high-risk request with the plain action', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [high] });
    await settled();
    w.all('button').find((b) => b.textContent === 'Deny')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'approval.answer', args: { id: 'ap2', decision: 'deny' } });
  });

  it('marks a request whose time is up as expired and takes the buttons away', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [{ ...normal, createdAt: 9000, expiresAt: 1000 }] });
    await settled();
    expect(w.text()).toContain('Expired. Denied automatically.');
    expect(w.all('button')).toHaveLength(0);
    expect(w.q('.card[data-state="expired"]')).not.toBeNull();
    expect(w.deps.attention).toHaveBeenLastCalledWith('approvals-1', false);
  });

  it('expires a request by its time to live and counts down each second', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 8 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [{ ...normal, createdAt: 0, expiresAt: 2000 }] });
    await settled();
    expect(w.q('.card')!.getAttribute('data-state')).toBe('open');
    await new Promise((r) => setTimeout(r, 2300));
    flushSync();
    expect(w.text()).toContain('Expired. Denied automatically.');
  }, 10_000);

  it('counts what does not fit', async () => {
    const w = await show(cfg('approvals', {}, { x: 0, y: 0, w: 6, h: 2 }));
    snap(w.ws, 'approvals', { seq: 1, pending: [normal, { ...normal, id: 'ap3' }, { ...normal, id: 'ap4' }] });
    await settled();
    expect(w.all('li')).toHaveLength(1);
    expect(w.text()).toContain('2 more waiting');
  });
});

