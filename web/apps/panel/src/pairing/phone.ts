// Logic for the Android pairing screen: the bridge surface it uses, parsing, host validation and the mapping from
// native pairing failures to messages. Loaded only with the lazy PhoneScreen chunk.
import { writable, type Readable, type Translate } from '@rustydeck/sdk';

/**
 * The strings of this screen ship in their own chunk (phone.en.json) so the entry bundle does not carry them. A language file
 * that translates a key wins, because its text differs from the key; otherwise the English text is used.
 */
export function withMessages(t: Translate, english: Record<string, string>): Translate {
  return (key, vars) => {
    const translated = t(key, vars);
    const text = english[key];
    if (translated !== key || text === undefined) return translated;
    return text.replace(/\{(\w+)\}/g, (whole, name: string) => (vars && name in vars ? String(vars[name]) : whole));
  };
}

/** The part of the shell bridge (bridge.ts) this screen calls. `pcs` returns JSON text in the real shell. */
export interface PhoneNative {
  pcs(): string | unknown[];
  selectPc(id: string): boolean | void;
  pairFromLink(link: string): boolean;
  startQrScan(): boolean;
  addPcHost(id: string, host: string): boolean;
  forgetPc(id: string): boolean;
}

export interface Pc {
  id: string;
  name: string;
  current: boolean;
  checkCode: string;
  hosts: string[];
}

export function parsePcs(raw: unknown): Pc[] {
  let list: unknown = raw;
  if (typeof raw === 'string') {
    try {
      list = JSON.parse(raw);
    } catch {
      return [];
    }
  }
  if (!Array.isArray(list)) return [];
  const out: Pc[] = [];
  for (const p of list as Array<Record<string, unknown> | null>) {
    if (!p || typeof p.id !== 'string' || !p.id) continue;
    out.push({
      id: p.id,
      name: typeof p.name === 'string' && p.name ? p.name : p.id,
      current: p.current === true,
      checkCode: typeof p.checkCode === 'string' ? p.checkCode : '',
      hosts: Array.isArray(p.hosts) ? p.hosts.filter((h): h is string => typeof h === 'string') : []
    });
  }
  return out;
}

/** The pairing link inside a pasted message, or null. Mirrors the shell's own extraction (up to whitespace or a quote). */
export function extractLink(text: string): string | null {
  const m = /rustydeck:\/\/[^\s"']+/.exec(text);
  return m ? m[0] : null;
}

export type HostError = 'empty' | 'scheme' | 'path' | 'port' | 'invalid';
export type HostCheck = { ok: true; host: string } | { ok: false; error: HostError };

const IPV4 = /^(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)(\.(25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)){3}$/;
const LABEL = /^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;

function isIpv6(s: string): boolean {
  if (!/^[0-9A-Fa-f:.]+$/.test(s) || !s.includes(':')) return false;
  let head = s;
  let groupsNeeded = 8;
  const lastColon = s.lastIndexOf(':');
  const tail = s.slice(lastColon + 1);
  if (tail.includes('.')) {
    if (!IPV4.test(tail)) return false;
    head = s.slice(0, lastColon + 1) + '0:0';
  }
  const halves = head.split('::');
  if (halves.length > 2) return false;
  const groups = (part: string): string[] | null => {
    if (part === '') return [];
    const g = part.split(':');
    return g.every((x) => /^[0-9A-Fa-f]{1,4}$/.test(x)) ? g : null;
  };
  const a = groups(halves[0]);
  if (!a) return false;
  if (halves.length === 1) return a.length === groupsNeeded;
  const b = groups(halves[1]);
  if (!b) return false;
  groupsNeeded -= 1;
  return a.length + b.length <= groupsNeeded;
}

/** A host name, IPv4 or IPv6 literal. No scheme, port or path. Brackets around an IPv6 literal are removed. */
export function checkHost(input: string): HostCheck {
  let s = input.trim();
  if (!s) return { ok: false, error: 'empty' };
  if (s.includes('://')) return { ok: false, error: 'scheme' };
  if (/[/?#@\\\s]/.test(s)) return { ok: false, error: 'path' };
  if (s.startsWith('[') && s.endsWith(']')) s = s.slice(1, -1);
  if (s.includes(':')) return isIpv6(s) ? { ok: true, host: s } : { ok: false, error: /^[^:]+:\d{1,5}$/.test(s) ? 'port' : 'invalid' };
  if (/^[\d.]+$/.test(s)) return IPV4.test(s) ? { ok: true, host: s } : { ok: false, error: 'invalid' };
  const name = s.endsWith('.') ? s.slice(0, -1) : s;
  if (name.length > 253 || !name.split('.').every((l) => LABEL.test(l))) return { ok: false, error: 'invalid' };
  return { ok: true, host: name };
}

export type PairFailureKey = 'BAD_LINK' | 'CODE_REJECTED' | 'CERT_MISMATCH' | 'UNREACHABLE' | 'BAD_RESPONSE' | 'STORAGE' | 'UNKNOWN';
const FAILURES: ReadonlySet<string> = new Set(['BAD_LINK', 'CODE_REJECTED', 'CERT_MISMATCH', 'UNREACHABLE', 'BAD_RESPONSE', 'STORAGE']);

export function failureKey(detail: string): PairFailureKey {
  return FAILURES.has(detail) ? (detail as PairFailureKey) : 'UNKNOWN';
}

export type PairPhase = 'idle' | 'scanning' | 'pairing' | 'paired' | 'failed';
export interface PairState {
  phase: PairPhase;
  /** PC id when paired. */
  pcId: string;
  failure: PairFailureKey | null;
  /** The scanner app is not installed, so the user has to paste. */
  noScanner: boolean;
}

export interface PairController {
  state: Readable<PairState>;
  submit(text: string): void;
  scan(): void;
  reset(): void;
  stop(): void;
}

const IDLE: PairState = { phase: 'idle', pcId: '', failure: null, noScanner: false };

/** A pairing report from the shell: also sent for a deep link opened outside the app, with no pairFromLink call before it. */
export type PairEvent = readonly ['pairing' | 'paired' | 'failed', string];

/** Drives pairing through the bridge. Progress and the result arrive through `window.rustydeck.onPair`. */
export function createPairController(bridge: PhoneNative, win: Window = window, initial: PairEvent | null = null): PairController {
  const state = writable<PairState>(IDLE);
  const prev = win.rustydeck?.onPair;
  const onPair = (s: 'pairing' | 'paired' | 'failed', detail: string): void => {
    if (s === 'pairing') state.set({ phase: 'pairing', pcId: '', failure: null, noScanner: false });
    else if (s === 'paired') state.set({ phase: 'paired', pcId: detail, failure: null, noScanner: false });
    else state.set({ phase: 'failed', pcId: '', failure: failureKey(detail), noScanner: false });
  };
  win.rustydeck = { ...win.rustydeck, onPair };
  if (initial) onPair(initial[0], initial[1]);

  const fail = (failure: PairFailureKey): void => state.set({ phase: 'failed', pcId: '', failure, noScanner: false });
  return {
    state: { subscribe: state.subscribe },
    submit(text) {
      const link = extractLink(text);
      if (!link) return fail('BAD_LINK');
      let ok = false;
      try {
        ok = bridge.pairFromLink(link);
      } catch {
        ok = false;
      }
      if (ok) state.set({ phase: 'pairing', pcId: '', failure: null, noScanner: false });
      else fail('BAD_LINK');
    },
    scan() {
      let ok = false;
      try {
        ok = bridge.startQrScan();
      } catch {
        ok = false;
      }
      state.set(ok ? { phase: 'scanning', pcId: '', failure: null, noScanner: false } : { ...IDLE, noScanner: true });
    },
    reset: () => state.set(IDLE),
    stop() {
      if (win.rustydeck?.onPair === onPair) win.rustydeck = { ...win.rustydeck, onPair: prev };
    }
  };
}
