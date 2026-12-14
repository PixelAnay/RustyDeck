import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import App from '../App.svelte';
import PhoneScreen from './PhoneScreen.svelte';
import RemovedScreen from './RemovedScreen.svelte';
import { createAccess } from './access';
import { checkHost, createPairController, extractLink, failureKey, parsePcs, withMessages, type PhoneNative } from './phone';
import { createPanelI18n } from '../i18n';
import { makeDeps, mountInto, preloadWidgets, settled, snap } from '../widgets/harness';

const LINK = 'rustydeck://pair?h=192.168.1.20&p=47601&fp=ab&c=ABCD1234&n=DESK';

interface Pc { id: string; name: string; current: boolean; checkCode?: string; hosts: string[] }

/** A bridge that behaves like the shell: `pcs` is JSON text, and pairing reports through window.rustydeck.onPair. */
function fakeBridge(initial: Pc[] = [], over: Partial<PhoneNative> = {}) {
  let list = initial.map((p) => ({ ...p }));
  const calls = { pair: [] as string[], scan: 0, select: [] as string[], addHost: [] as Array<[string, string]>, forget: [] as string[] };
  const bridge: PhoneNative = {
    pcs: () => JSON.stringify(list),
    selectPc(id) {
      calls.select.push(id);
      list = list.map((p) => ({ ...p, current: p.id === id }));
      return true;
    },
    pairFromLink(link) {
      calls.pair.push(link);
      return true;
    },
    startQrScan() {
      calls.scan++;
      return true;
    },
    addPcHost(id, host) {
      calls.addHost.push([id, host]);
      list = list.map((p) => (p.id === id ? { ...p, hosts: [...p.hosts, host] } : p));
      return true;
    },
    forgetPc(id) {
      calls.forget.push(id);
      list = list.filter((p) => p.id !== id);
      return true;
    },
    ...over
  };
  return { bridge, calls, setList: (l: Pc[]) => (list = l) };
}

const t = createPanelI18n().t;
const cleanups: Array<() => void> = [];
afterEach(() => {
  while (cleanups.length) cleanups.pop()?.();
  document.body.innerHTML = '';
  window.rustydeck = undefined;
  delete window.RustyDeckNative;
});

function mountPhone(bridge: PhoneNative, extra: Record<string, unknown> = {}) {
  const onclose = vi.fn();
  const onpaired = vi.fn();
  const m = mountInto(PhoneScreen, { t, bridge, onclose, onpaired, ...extra });
  cleanups.push(m.destroy);
  const q = <T extends Element = HTMLElement>(s: string) => m.target.querySelector<T>(s);
  const button = (label: string) => [...m.target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label) as HTMLButtonElement | undefined;
  const type = (el: HTMLInputElement | HTMLTextAreaElement, value: string) => {
    el.value = value;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
  };
  const onPair = (s: 'pairing' | 'paired' | 'failed', d: string) => {
    window.rustydeck?.onPair?.(s, d);
    flushSync();
  };
  return { ...m, q, button, type, onPair, onclose, onpaired, text: () => m.target.textContent ?? '' };
}

describe('pairing link helpers', () => {
  it('finds the link inside a pasted message and stops at whitespace or a quote', () => {
    expect(extractLink(`Pair your phone: ${LINK} (valid for 5 minutes)`)).toBe(LINK);
    expect(extractLink(`"${LINK}"`)).toBe(LINK);
    expect(extractLink('http://example.com/pair')).toBeNull();
    expect(extractLink('')).toBeNull();
  });

  it('parses the PC list and drops malformed entries', () => {
    const pcs = parsePcs(JSON.stringify([{ id: 'a', name: 'DESK', current: true, checkCode: 'AB12', hosts: ['1.2.3.4', 5] }, { name: 'no id' }, null, { id: 'b' }]));
    expect(pcs).toEqual([
      { id: 'a', name: 'DESK', current: true, checkCode: 'AB12', hosts: ['1.2.3.4'] },
      { id: 'b', name: 'b', current: false, checkCode: '', hosts: [] }
    ]);
    expect(parsePcs('not json')).toEqual([]);
    expect(parsePcs('{}')).toEqual([]);
    expect(parsePcs([{ id: 'x', name: 'X' }])).toHaveLength(1);
  });

  it('maps every native failure name and falls back for unknown ones', () => {
    for (const k of ['BAD_LINK', 'CODE_REJECTED', 'CERT_MISMATCH', 'UNREACHABLE', 'BAD_RESPONSE', 'STORAGE']) expect(failureKey(k)).toBe(k);
    expect(failureKey('SOMETHING_NEW')).toBe('UNKNOWN');
  });

  it('uses a translated string when a language file has one, English otherwise', () => {
    const base = (key: string, vars?: Record<string, unknown>): string => (key === 'a' ? `Hallo ${vars?.n}` : key);
    const tr = withMessages(base, { a: 'Hello {n}', b: 'Bye {n}' });
    expect(tr('a', { n: 1 })).toBe('Hallo 1');
    expect(tr('b', { n: 2 })).toBe('Bye 2');
    expect(tr('c')).toBe('c');
  });
});

describe('host validation', () => {
  it.each([
    ['pc-name.local', 'pc-name.local'],
    ['DESK', 'DESK'],
    ['192.168.1.20', '192.168.1.20'],
    ['  10.0.0.5  ', '10.0.0.5'],
    ['fe80::1', 'fe80::1'],
    ['::1', '::1'],
    ['[2001:db8::2]', '2001:db8::2'],
    ['2001:db8:0:0:0:0:0:1', '2001:db8:0:0:0:0:0:1'],
    ['::ffff:192.168.1.1', '::ffff:192.168.1.1'],
    ['my.pc.example.com.', 'my.pc.example.com']
  ])('accepts %s', (input, host) => {
    expect(checkHost(input)).toEqual({ ok: true, host });
  });

  it.each([
    ['', 'empty'],
    ['   ', 'empty'],
    ['http://pc.local', 'scheme'],
    ['https://192.168.1.2/', 'scheme'],
    ['pc.local/path', 'path'],
    ['pc.local?x=1', 'path'],
    ['user@pc.local', 'path'],
    ['my pc', 'path'],
    ['pc.local:47601', 'port'],
    ['192.168.1.20:47601', 'port'],
    ['999.1.1.1', 'invalid'],
    ['1.2.3', 'invalid'],
    ['-bad.local', 'invalid'],
    ['bad_name.local', 'invalid'],
    ['a..b', 'invalid'],
    ['fe80::1::2', 'invalid'],
    ['1:2:3', 'invalid'],
    ['gggg::1', 'invalid'],
    ['1:2:3:4:5:6:7:8:9', 'invalid']
  ])('rejects %j as %s', (input, error) => {
    expect(checkHost(input)).toEqual({ ok: false, error });
  });
});

describe('pairing controller', () => {
  it('reports pairing, paired and failed from onPair and restores the previous callback on stop', () => {
    const { bridge } = fakeBridge();
    const prev = vi.fn();
    window.rustydeck = { onPair: prev };
    const c = createPairController(bridge);
    let last = '';
    c.state.subscribe((s) => (last = `${s.phase}:${s.pcId}:${s.failure}`));
    window.rustydeck?.onPair?.('pairing', '');
    expect(last).toBe('pairing::null');
    window.rustydeck?.onPair?.('paired', 'pc_1');
    expect(last).toBe('paired:pc_1:null');
    window.rustydeck?.onPair?.('failed', 'CERT_MISMATCH');
    expect(last).toBe('failed::CERT_MISMATCH');
    c.stop();
    expect(window.rustydeck?.onPair).toBe(prev);
  });

  it('treats a throwing bridge as a failure instead of crashing', () => {
    const { bridge } = fakeBridge([], { pairFromLink: () => { throw new Error('boom'); }, startQrScan: () => { throw new Error('boom'); } });
    const c = createPairController(bridge);
    let last = '';
    c.state.subscribe((s) => (last = `${s.phase}:${s.failure}:${s.noScanner}`));
    c.submit(LINK);
    expect(last).toBe('failed:BAD_LINK:false');
    c.scan();
    expect(last).toBe('idle:null:true');
  });
});

describe('Android pairing screen', () => {
  it('starts on the pairing form when no PC is paired, with an honest empty state', () => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    expect(p.text()).toContain('Pair this phone');
    expect(p.text()).toContain('No PC is paired with this phone yet.');
    expect(p.q('ul.pcs')).toBeNull();
    expect(p.button('Pair with this link')?.disabled).toBe(true);
    expect(document.activeElement?.id).toBe('phone-h');
  });

  it('passes the link found in a pasted message to pairFromLink and shows progress', () => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    p.type(p.q<HTMLTextAreaElement>('#pair-link')!, `Hi, pair here ${LINK} thanks`);
    expect(p.button('Pair with this link')?.disabled).toBe(false);
    p.button('Pair with this link')!.click();
    flushSync();
    expect(s.calls.pair).toEqual([LINK]);
    expect(p.button('Pairing')?.getAttribute('aria-busy')).toBe('true');
    expect(p.button('Pairing')?.disabled).toBe(true);
    expect(p.q<HTMLTextAreaElement>('#pair-link')!.disabled).toBe(true);
    p.onPair('pairing', '');
    expect(p.button('Pairing')).toBeDefined();
  });

  it('shows the paired PC with its check code, then opens the panel', () => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    p.type(p.q<HTMLTextAreaElement>('#pair-link')!, LINK);
    p.button('Pair with this link')!.click();
    s.setList([{ id: 'pc_1', name: 'DESK', current: true, checkCode: 'AB12 CD34', hosts: ['192.168.1.20'] }]);
    p.onPair('paired', 'pc_1');
    expect(p.text()).toContain('Paired with DESK');
    expect(p.text()).toContain('Check code AB12 CD34');
    expect(p.text()).toContain('DESK');
    p.button('Open the panel')!.click();
    expect(p.onpaired).toHaveBeenCalledTimes(1);
  });

  it('refuses text without a link and a link the shell rejects, without sending the first to the bridge', () => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    p.type(p.q<HTMLTextAreaElement>('#pair-link')!, 'just some words');
    p.button('Pair with this link')!.click();
    flushSync();
    expect(s.calls.pair).toEqual([]);
    expect(p.q('[role="alert"]')?.textContent).toContain('not a RustyDeck pairing link');
    const s2 = fakeBridge([], { pairFromLink: () => false });
    const p2 = mountPhone(s2.bridge);
    p2.type(p2.q<HTMLTextAreaElement>('#pair-link')!, LINK);
    p2.button('Pair with this link')!.click();
    flushSync();
    expect(p2.q('[role="alert"]')?.textContent).toContain('not a RustyDeck pairing link');
  });

  it.each([
    ['CODE_REJECTED', 'rejected the pairing code', 'Start a new pairing in the editor'],
    ['CERT_MISMATCH', 'different computer answered', 'comes from your own PC'],
    ['UNREACHABLE', 'could not reach your computer', 'same Wi-Fi network'],
    ['BAD_RESPONSE', 'could not understand the reply', 'Update RustyDeck'],
    ['STORAGE', 'could not save the pairing', 'free storage'],
    ['BAD_LINK', 'not a RustyDeck pairing link', 'starts with rustydeck://pair'],
    ['SURPRISE', 'Pairing failed', 'Start a new pairing in the editor']
  ])('maps %s to what happened and what to do next, and lets the user retry', (name, what, next) => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    p.type(p.q<HTMLTextAreaElement>('#pair-link')!, LINK);
    p.button('Pair with this link')!.click();
    p.onPair('failed', name);
    const alert = p.q('[role="alert"]')!;
    expect(alert.textContent).toContain(what);
    expect(alert.textContent).toContain(next);
    expect(p.q('#pair-link')?.getAttribute('aria-invalid')).toBe('true');
    expect(p.q<HTMLTextAreaElement>('#pair-link')!.value).toBe(LINK);
    expect(p.button('Pair with this link')?.disabled).toBe(false);
  });

  it('scans a QR code through the shell, and points to paste when no scanner app exists', () => {
    const s = fakeBridge();
    const p = mountPhone(s.bridge);
    p.button('Scan QR code')!.click();
    flushSync();
    expect(s.calls.scan).toBe(1);
    expect(p.text()).toContain('The scanner app is open.');
    p.onPair('pairing', '');
    p.onPair('failed', 'CODE_REJECTED');
    expect(p.q('[role="alert"]')?.textContent).toContain('rejected the pairing code');

    const none = fakeBridge([], { startQrScan: () => false });
    const q = mountPhone(none.bridge);
    q.button('Scan QR code')!.click();
    flushSync();
    expect(q.text()).toContain('No QR scanner app is installed on this phone. Paste the pairing link instead.');
    expect(q.q('#pair-link')).not.toBeNull();
  });

  it('closes with Escape and with the close button', () => {
    const p = mountPhone(fakeBridge().bridge);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(p.onclose).toHaveBeenCalledTimes(1);
    p.q('button[aria-label="Close"]')!.click();
    expect(p.onclose).toHaveBeenCalledTimes(2);
  });

  it('explains a removed phone above the form', () => {
    const p = mountPhone(fakeBridge().bridge, { reason: 'removed' });
    expect(p.q('[role="status"]')?.textContent).toContain('Your computer removed this phone.');
  });
});

describe('PC list', () => {
  const two: Pc[] = [
    { id: 'a', name: 'DESK', current: true, checkCode: 'AB12 CD34', hosts: ['192.168.1.20', 'desk.local'] },
    { id: 'b', name: 'LAPTOP', current: false, hosts: [] }
  ];

  it('lists name, addresses, check code and the PC in use', () => {
    const p = mountPhone(fakeBridge(two).bridge);
    const rows = [...p.target.querySelectorAll('li.pc')];
    expect(rows).toHaveLength(2);
    expect(rows[0]?.textContent).toContain('DESK');
    expect(rows[0]?.textContent).toContain('In use');
    expect(rows[0]?.textContent).toContain('192.168.1.20, desk.local');
    expect(rows[0]?.textContent).toContain('Check code AB12 CD34');
    expect(rows[1]?.textContent).not.toContain('In use');
    expect(rows[1]?.textContent).toContain('No saved addresses');
    expect(p.text()).toContain('Pair another PC');
  });

  it('switches to another PC and moves the marker', () => {
    const s = fakeBridge(two);
    const p = mountPhone(s.bridge);
    const rows = () => [...p.target.querySelectorAll('li.pc')];
    expect([...rows()[0]!.querySelectorAll('button')].some((b) => b.textContent === 'Use this PC')).toBe(false);
    [...rows()[1]!.querySelectorAll('button')].find((b) => b.textContent === 'Use this PC')!.click();
    flushSync();
    expect(s.calls.select).toEqual(['b']);
    expect(rows()[1]?.textContent).toContain('In use');
    expect(rows()[0]?.textContent).not.toContain('In use');
  });

  it('says so when the shell refuses to switch', () => {
    const s = fakeBridge(two, { selectPc: () => false });
    const p = mountPhone(s.bridge);
    [...p.target.querySelectorAll('li.pc')][1]!.querySelectorAll('button')[0]!.click();
    flushSync();
    expect(p.text()).toContain('could not switch to this PC');
  });

  it('validates a manual address before calling the bridge, then saves a good one', () => {
    const s = fakeBridge(two);
    const p = mountPhone(s.bridge);
    const row = () => p.target.querySelectorAll('li.pc')[0]!;
    [...row().querySelectorAll('button')].find((b) => b.textContent === 'Add address')!.click();
    flushSync();
    const input = row().querySelector<HTMLInputElement>('input')!;
    expect(row().querySelector('label')?.textContent).toBe('Host name or IP address');
    const submit = () => {
      row().querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      flushSync();
    };
    for (const [bad, msg] of [['', 'Type a host name'], ['http://desk.local', 'Leave out the http://'], ['desk.local/x', 'Leave out paths'], ['desk.local:47601', 'Leave out the port'], ['999.1.1.1', 'not a valid host name']] as const) {
      p.type(input, bad);
      submit();
      expect(row().querySelector('[role="alert"]')?.textContent).toContain(msg);
      expect(input.getAttribute('aria-invalid')).toBe('true');
    }
    expect(s.calls.addHost).toEqual([]);
    p.type(input, '[fe80::5]');
    submit();
    expect(s.calls.addHost).toEqual([['a', 'fe80::5']]);
    expect(row().querySelector('form')).toBeNull();
    expect(row().textContent).toContain('Saved fe80::5.');
    expect(row().textContent).toContain('fe80::5');
  });

  it('shows a message when the shell does not accept the address', () => {
    const p = mountPhone(fakeBridge(two, { addPcHost: () => false }).bridge);
    const row = () => p.target.querySelectorAll('li.pc')[0]!;
    [...row().querySelectorAll('button')].find((b) => b.textContent === 'Add address')!.click();
    flushSync();
    p.type(row().querySelector<HTMLInputElement>('input')!, 'desk2.local');
    row().querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    flushSync();
    expect(row().querySelector('[role="alert"]')?.textContent).toContain('did not accept that address');
  });

  it('asks before forgetting, keeps on cancel, forgets on confirm', () => {
    const s = fakeBridge(two);
    const p = mountPhone(s.bridge);
    const row = (i: number) => p.target.querySelectorAll('li.pc')[i]!;
    const btn = (r: Element, label: string) => [...r.querySelectorAll('button')].find((b) => b.textContent === label)!;
    btn(row(1), 'Forget').click();
    flushSync();
    expect(row(1).textContent).toContain('Forget LAPTOP?');
    expect(s.calls.forget).toEqual([]);
    btn(row(1), 'Keep it').click();
    flushSync();
    expect(s.calls.forget).toEqual([]);
    expect(row(1).textContent).not.toContain('Forget LAPTOP?');
    btn(row(1), 'Forget').click();
    flushSync();
    btn(row(1), 'Forget this PC').click();
    flushSync();
    expect(s.calls.forget).toEqual(['b']);
    expect(p.target.querySelectorAll('li.pc')).toHaveLength(1);
  });

  it('Escape closes an open confirmation before it closes the screen', () => {
    const s = fakeBridge(two);
    const p = mountPhone(s.bridge);
    [...p.target.querySelectorAll('li.pc')][1]!.querySelectorAll('button')[2]!.click();
    flushSync();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    flushSync();
    expect(p.onclose).not.toHaveBeenCalled();
    expect(p.target.querySelector('[role="alertdialog"]')).toBeNull();
  });
});

describe('inside the panel shell', () => {
  beforeAll(preloadWidgets, 60_000);

  function boot(bridge: PhoneNative, opts: { extra?: Partial<PhoneNative> } = {}) {
    const env = makeDeps();
    const native = { connect: () => {}, send: () => {}, close: () => {}, ...bridge, ...opts.extra };
    const access = createAccess({ session: env.session, kind: 'android', browserPairing: false, probe: async () => false, native: native as never });
    const m = mountInto(App, { session: env.session, deps: env.deps, access, native });
    cleanups.push(m.destroy, () => access.stop());
    return { ...env, ...m, access, text: () => m.target.textContent ?? '' };
  }

  it('opens the pairing screen by itself when offline with no paired PC', async () => {
    const s = fakeBridge();
    const a = boot(s.bridge);
    expect(a.target.querySelector('#pair-link')).toBeNull();
    a.ws.close();
    await settled();
    expect(a.target.querySelector('#pair-link')).not.toBeNull();
    expect(a.text()).toContain('Pair this phone');
  });

  it('does not open it while paired PCs exist, and offers it from the offline banner', async () => {
    const s = fakeBridge([{ id: 'a', name: 'DESK', current: true, hosts: ['1.2.3.4'] }]);
    const a = boot(s.bridge);
    a.ws.close();
    await settled();
    expect(a.target.querySelector('#pair-link')).toBeNull();
    const manage = [...a.target.querySelectorAll('.banner button')].find((b) => b.textContent === 'PCs') as HTMLButtonElement;
    manage.click();
    await settled();
    expect(a.text()).toContain('Paired PCs');
    expect(a.text()).toContain('DESK');
    (a.target.querySelector('button[aria-label="Close"]') as HTMLButtonElement).click();
    await settled();
    expect(a.target.querySelector('.banner')).not.toBeNull();
  });

  it('opens from the page overview', async () => {
    const s = fakeBridge([{ id: 'a', name: 'DESK', current: true, hosts: [] }]);
    const a = boot(s.bridge);
    snap(a.ws, 'layout', { grid: { cols: 12, rows: 6 }, idleReturnSec: 20, pages: [{ id: 'home', title: 'Home', home: true, widgets: [{ id: 'clk', type: 'clock', at: [0, 0, 4, 2] }] }, { id: 'two', title: 'Two', widgets: [] }] });
    await settled();
    (a.target.querySelector('button.dots') as HTMLButtonElement).click();
    flushSync();
    const open = [...a.target.querySelectorAll('.overview button')].find((b) => b.textContent === 'This phone and its PCs') as HTMLButtonElement;
    expect(open).toBeDefined();
    open.click();
    await settled();
    expect(a.target.querySelector('.overview')).toBeNull();
    expect(a.text()).toContain('Paired PCs');
  });

  it('opens with the report of a deep link that arrives while the screen is closed', async () => {
    const s = fakeBridge([{ id: 'a', name: 'DESK', current: true, hosts: [] }]);
    const a = boot(s.bridge);
    await settled();
    expect(a.target.querySelector('#pair-link')).toBeNull();
    window.rustydeck?.onPair?.('pairing', '');
    await settled();
    expect(a.target.querySelector('#pair-link')).not.toBeNull();
    expect(a.text()).toContain('Pairing');
    expect(s.calls.pair).toEqual([]);
    window.rustydeck?.onPair?.('failed', 'CODE_REJECTED');
    await settled();
    expect(a.target.querySelector('.error')?.textContent).toContain('code');
  });

  it('leads the revoked flow into pairing, and back to the panel after a new pairing', async () => {
    const s = fakeBridge([{ id: 'a', name: 'DESK', current: true, hosts: [] }]);
    const a = boot(s.bridge);
    a.session.revoked.set(true);
    await settled();
    expect(a.text()).toContain('This phone was removed');
    expect(s.calls.forget).toEqual(['a']);
    (a.target.querySelector('main.removed .btn.primary') as HTMLButtonElement).click();
    await settled();
    expect(a.text()).toContain('Your computer removed this phone.');
    expect(a.target.querySelector('#pair-link')).not.toBeNull();
    const ta = a.target.querySelector('#pair-link') as HTMLTextAreaElement;
    ta.value = LINK;
    ta.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    [...a.target.querySelectorAll('button')].find((b) => b.textContent === 'Pair with this link')!.click();
    s.setList([{ id: 'n', name: 'NEW-PC', current: true, hosts: [] }]);
    window.rustydeck?.onPair?.('paired', 'n');
    await settled();
    expect(a.text()).toContain('Paired with NEW-PC');
    [...a.target.querySelectorAll('button')].find((b) => b.textContent === 'Open the panel')!.click();
    await settled();
    expect(a.text()).not.toContain('This phone was removed');
    expect(a.target.querySelector('#pair-link')).toBeNull();
  });

  it('hides every pairing control when the shell has no pairing bridge', async () => {
    const env = makeDeps();
    const m = mountInto(App, { session: env.session, deps: env.deps, native: { connect() {}, send() {}, close() {} } });
    cleanups.push(m.destroy);
    env.ws.close();
    await settled();
    expect(m.target.querySelector('.banner button')).toBeNull();
    expect(m.target.querySelector('#pair-link')).toBeNull();
  });

  it('shows the plain removed screen without a button when the bridge cannot pair', () => {
    const m = mountInto(RemovedScreen, { t, pcName: 'DESK' });
    cleanups.push(m.destroy);
    expect(m.target.querySelector('button')).toBeNull();
  });
});
