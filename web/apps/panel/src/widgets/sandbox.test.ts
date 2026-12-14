// The widget plugin sandbox (BLUEPRINT.md 16.1 and 16.5): the host that checks every message of the frame, the document it builds,
// and the Custom HTML widget that runs on it.
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { preloadWidgets, settled, snap } from './harness';
import { cfg, cleanAll, flushSync, show } from './ext-test-kit';
import { allowed, buildDoc, createHost, MAX_HTML_BYTES, MAX_MESSAGE_CHARS, MAX_TOPICS, parseList, PLUGIN_STRINGS, themeCss, type HostEnv } from './sandbox';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

function env(over: Partial<HostEnv> = {}) {
  const posted: Array<Record<string, unknown>> = [];
  const offs: string[] = [];
  const attention = vi.fn();
  let t = 0;
  const e: HostEnv = {
    post: (m) => posted.push(m),
    topic: (id, cb) => {
      cb({ id });
      return () => offs.push(id);
    },
    act: vi.fn(async () => ({ ok: true })),
    options: () => ({ color: 'red' }),
    size: () => ({ w: 4, h: 2, cellPx: 64, orientation: 'landscape' }),
    strings: () => ({ 'common.noData': 'No data' }),
    attention,
    reads: ['sys.cpu', 'push.*'],
    actions: ['shortcut.run'],
    now: () => t,
    ...over
  };
  return { e, posted, offs, attention, advance: (ms: number) => (t += ms), host: createHost(e) };
}
const msg = (m: Record<string, unknown>) => ({ rd: 1, ...m });

describe('helpers', () => {
  it('parses lists of ids from text', () => {
    expect(parseList('a, b\nc  d')).toEqual(['a', 'b', 'c', 'd']);
    expect(parseList(['x', ' ', 3, 'y'])).toEqual(['x', 'y']);
    expect(parseList(undefined)).toEqual([]);
  });

  it('matches exact ids and a trailing star, never a bare star', () => {
    expect(allowed(['sys.cpu'], 'sys.cpu')).toBe(true);
    expect(allowed(['sys.cpu'], 'sys.cpu.x')).toBe(false);
    expect(allowed(['sys.*'], 'sys.mem')).toBe(true);
    expect(allowed(['sys.*'], 'syslog')).toBe(false);
    expect(allowed(['*'], 'anything')).toBe(false);
    expect(allowed([], 'sys.cpu')).toBe(false);
  });

  it('puts only safe values in the theme', () => {
    const css = themeCss({ '--text': '#eee', '--accent': 'red; background:url(//evil)', 'color': 'red', '--x': 'rgb(1, 2, 3)' });
    expect(css).toBe(':root{--text:#eee;--x:rgb(1, 2, 3)}');
  });

  it('builds a document whose first element is the CSP, with no network and no navigation', () => {
    const doc = buildDoc('<p id="x">hi</p>', { '--text': '#fff' });
    expect(doc.indexOf('Content-Security-Policy')).toBeLessThan(doc.indexOf('<p id="x">'));
    expect(doc).toContain("default-src 'none'");
    expect(doc).toContain("form-action 'none'");
    expect(doc).toContain("base-uri 'none'");
    expect(doc).not.toMatch(/connect-src|img-src https?:/);
    expect(doc).toContain('--text:#fff');
    for (const fn of ['options', 'size', 't', 'attention', 'on', 'act']) expect(doc).toContain(`${fn}:function`);
  });

  it('lists the strings a plugin can read', () => {
    expect(PLUGIN_STRINGS.length).toBeGreaterThan(0);
  });
});

describe('host', () => {
  it('answers ready with the options, the size and the strings', () => {
    const { host, posted } = env();
    host.message(msg({ t: 'ready' }));
    expect(posted).toEqual([{ rd: 1, t: 'init', options: { color: 'red' }, size: { w: 4, h: 2, cellPx: 64, orientation: 'landscape' }, strings: { 'common.noData': 'No data' } }]);
  });

  it('forwards the size when the grid changes', () => {
    const { host, posted } = env();
    host.size();
    expect(posted[0]).toMatchObject({ t: 'size', size: { w: 4 } });
  });

  it('subscribes only to declared topics, once each, and at most the cap', () => {
    const { host, posted } = env({ reads: ['sys.cpu', 'push.*'] });
    host.message(msg({ t: 'sub', topic: 'sys.cpu' }));
    host.message(msg({ t: 'sub', topic: 'sys.cpu' }));
    host.message(msg({ t: 'sub', topic: 'sys.mem' }));
    host.message(msg({ t: 'sub', topic: 7 }));
    expect(posted).toEqual([{ rd: 1, t: 'topic', topic: 'sys.cpu', state: { id: 'sys.cpu' } }]);
    const many = env({ reads: ['push.*'] });
    for (let i = 0; i < MAX_TOPICS + 5; i++) {
      many.host.message(msg({ t: 'sub', topic: `push.k${i}` }));
      many.advance(100);
    }
    expect(many.posted).toHaveLength(MAX_TOPICS);
  });

  it('runs only declared actions and answers with the outcome', async () => {
    const { host, posted, e } = env();
    host.message(msg({ t: 'act', id: 1, action: 'shortcut.run', args: { id: 'a' } }));
    host.message(msg({ t: 'act', id: 2, action: 'system.power' }));
    await Promise.resolve();
    await Promise.resolve();
    expect(e.act).toHaveBeenCalledTimes(1);
    expect(e.act).toHaveBeenCalledWith('shortcut.run', { id: 'a' });
    expect(posted).toContainEqual({ rd: 1, t: 'res', id: 2, ok: false, error: { message: 'not_declared' } });
    expect(posted).toContainEqual({ rd: 1, t: 'res', id: 1, ok: true });
  });

  it('reports a failed action without leaking details', async () => {
    const { host, posted } = env({ act: async () => { throw new Error('secret path C:\\x'); } });
    host.message(msg({ t: 'act', id: 1, action: 'shortcut.run' }));
    await new Promise((r) => setTimeout(r, 0));
    expect(posted).toEqual([{ rd: 1, t: 'res', id: 1, ok: false, error: { message: 'failed' } }]);
  });

  it('limits messages to 20 per second and starts again the next second', () => {
    const { host, posted, advance, e } = env();
    for (let i = 1; i <= 25; i++) host.message(msg({ t: 'act', id: i, action: 'shortcut.run' }));
    expect(e.act).toHaveBeenCalledTimes(20);
    expect(posted.filter((m) => (m.error as { message: string } | undefined)?.message === 'rate_limited')).toHaveLength(5);
    advance(1000);
    host.message(msg({ t: 'act', id: 99, action: 'shortcut.run' }));
    expect(e.act).toHaveBeenCalledTimes(21);
  });

  it('drops a flood of other messages silently', () => {
    const { host, attention } = env();
    for (let i = 0; i < 40; i++) host.message(msg({ t: 'att', on: i % 2 === 0 }));
    expect(attention).toHaveBeenCalledTimes(20);
  });

  it('ignores messages over 16 KB, foreign shapes and bad types', () => {
    const { host, posted, e } = env();
    host.message(msg({ t: 'act', id: 1, action: 'shortcut.run', args: 'x'.repeat(MAX_MESSAGE_CHARS) }));
    host.message({ t: 'ready' });
    host.message({ rd: 2, t: 'ready' });
    host.message(msg({ t: 5 }));
    host.message('ready');
    host.message(null);
    host.message(msg({ t: 'act', id: 'one', action: 'shortcut.run' }));
    expect(posted).toEqual([]);
    expect(e.act).not.toHaveBeenCalled();
  });

  it('passes the attention flag of the widget and clears it with the frame', () => {
    const { host, attention, offs } = env();
    host.message(msg({ t: 'att', on: true }));
    host.message(msg({ t: 'att', on: 'yes' }));
    expect(attention).toHaveBeenCalledTimes(1);
    expect(attention).toHaveBeenLastCalledWith(true);
    host.message(msg({ t: 'sub', topic: 'sys.cpu' }));
    host.dispose();
    expect(attention).toHaveBeenLastCalledWith(false);
    expect(offs).toEqual(['sys.cpu']);
  });
});

describe('custom-html widget', () => {
  it('needs HTML first', async () => {
    const w = await show(cfg('custom-html'));
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain('Paste the HTML of the widget.');
  });

  it('runs the HTML in a frame that has scripts and nothing else', async () => {
    const w = await show(cfg('custom-html', { html: '<p id="mine">hello</p><script>1</script>', label: 'Mine' }));
    const frame = w.q<HTMLIFrameElement>('iframe')!;
    expect(frame.getAttribute('sandbox')).toBe('allow-scripts');
    expect(frame.getAttribute('referrerpolicy')).toBe('no-referrer');
    expect(frame.getAttribute('srcdoc')).toContain("default-src 'none'");
    expect(frame.getAttribute('srcdoc')).toContain('<p id="mine">hello</p>');
    expect(frame.getAttribute('title')).toBe('Mine');
    // The widget's HTML is never put into the panel's own DOM.
    expect(w.target.querySelector('#mine')).toBeNull();
  });

  it('refuses HTML that is too large', async () => {
    const w = await show(cfg('custom-html', { html: 'x'.repeat(MAX_HTML_BYTES + 1) }));
    expect(w.q('iframe')).toBeNull();
    expect(w.text()).toContain('This widget is too large to run.');
  });

  it('serves a declared topic to the frame, and ignores a message that did not come from it', async () => {
    const w = await show(cfg('custom-html', { html: '<b>x</b>', reads: 'push.*', actions: 'shortcut.run' }));
    const frame = w.q<HTMLIFrameElement>('iframe')!;
    const win = frame.contentWindow;
    if (!win) return; // The DOM of this test runner has no frame window; the host logic is covered above.
    const posted: unknown[] = [];
    vi.spyOn(win, 'postMessage').mockImplementation((m: unknown) => void posted.push(m));
    const send = (data: unknown, source: unknown = win) => window.dispatchEvent(Object.assign(new Event('message'), { data, source }));
    send(msg({ t: 'sub', topic: 'push.k' }), window);
    flushSync();
    expect(posted).toEqual([]);
    send(msg({ t: 'sub', topic: 'push.k' }));
    snap(w.ws, 'push.k', { value: 3 });
    await settled();
    expect(JSON.stringify(posted)).toContain('push.k');
  });
});
