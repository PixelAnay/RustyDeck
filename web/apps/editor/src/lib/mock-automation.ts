// Demo and test stand-in for the shortcut, rule, webhook, plugin, capability and font routes.
// It follows the agent's shapes (docs/topics-m6.md, docs/topics-m7.md, plugins_api.rs). Nothing here runs anything:
// a shortcut test only answers.
import type { FontEntry } from './appearance';
import type { PushValue } from './webhooks';

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

function bodyOf(init?: RequestInit): Record<string, unknown> {
  if (typeof init?.body !== 'string') return {};
  try {
    const v = JSON.parse(init.body) as unknown;
    return typeof v === 'object' && v !== null ? (v as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

/** The `caps` topic as the agent publishes it (docs/topics-m6.md), with a few capabilities missing. */
export const DEMO_CAPS = {
  caps: ['media.control', 'audio.master', 'audio.perApp', 'audio.devices', 'audio.mic', 'input.keys', 'launch.program', 'sys.procs', 'sys.privacy', 'sys.apps', 'sys.power'],
  details: {
    'input.text': { available: false, reason: 'Windows has not allowed RustyDeck to type text. Allow it in the system settings.' },
    'sys.gpu.nvidia': { available: false, reason: 'Needs an NVIDIA graphics card and the nvidia-smi program.' },
    'audio.perApp': { available: true, reason: null }
  }
};

/** What `GET /api/plugins` lists: one `Review` per plugin. */
interface Review {
  id: string;
  name: string;
  version: string;
  author: string;
  license: string;
  description: string;
  kind: string | null;
  runsCode: boolean;
  warnings: string[];
  hosts: string[];
  reads: string[];
  topics: string[];
  actions: { id: string; action: string; label: string; risk: string }[];
  settings: unknown[];
  secrets: string[];
  widgets: string[];
  hash: string;
  enabled: boolean;
  approved: boolean;
  disabledReason: string | null;
}

const DEMO_PLUGIN: Review = {
  id: 'obs',
  name: 'OBS Studio',
  version: '1.0.0',
  author: 'RustyDeck',
  license: 'MIT',
  description: 'Scenes, recording and streaming controls for OBS Studio.',
  kind: 'process',
  runsCode: true,
  warnings: ['This plugin runs a program on your computer with your user rights. It can read your files and use the network. Only enable it if you trust its author.'],
  hosts: ['127.0.0.1:4455'],
  reads: [],
  topics: ['obs.state'],
  actions: [{ id: 'obs.setScene', action: 'setScene', label: 'Switch scene', risk: 'confirm' }],
  settings: [],
  secrets: ['password'],
  widgets: ['obs'],
  hash: 'sha256:9f2c1d7a0b43',
  enabled: false,
  approved: false,
  disabledReason: null
};

export interface AutomationMock {
  handle: (path: string, method: string, init?: RequestInit) => Response | null;
  /** Answers one hub `act` the way the agent would: `{ ok }` or an error code. */
  act: (action: string, args: unknown) => { ok: true } | { ok: false; code: string; message: string };
  /** Shortcut ids that were run with `act`. */
  ran: string[];
  push: (key: string, value: string, at?: number) => void;
  /** The `rules.state` topic as the agent would publish it now. */
  rulesState: () => unknown;
}

export function createAutomationMock(
  now: () => number = () => Date.now(),
  onRulesState: () => void = () => undefined,
  /** Ids of the saved shortcuts. An `act` for any other id is refused as unknown. */
  knownActions: () => string[] = () => []
): AutomationMock {
  const ran: string[] = [];
  let values: PushValue[] = [];
  let requireKey = false;
  let lanEnabled = false;
  let keySet = false;
  let pausedUntil: number | null = null;
  let plugins: Review[] = [];
  let fonts: FontEntry[] = [];

  const webhooks = () => ({ requireKey, keySet, lanEnabled, values });
  const rulesState = () => ({
    paused: pausedUntil !== null && pausedUntil > now(),
    pausedUntil: pausedUntil !== null && pausedUntil > now() ? pausedUntil : null,
    rules: [{ id: 'rule_1', name: 'rule_1', enabled: true, active: false, pending: true, lastFiredMs: null, sentence: '' }],
    errors: {}
  });

  const act: AutomationMock['act'] = (action, args) => {
    if (!knownActions().includes(action) && action !== 'sc_denied') return { ok: false, code: 'unknown_action', message: 'There is no shortcut with this id.' };
    if (action === 'sc_denied') return { ok: false, code: 'not_allowed', message: 'This shortcut needs permission.' };
    if (typeof args === 'object' && args !== null && 'value' in args && typeof (args as { value: unknown }).value !== 'number') {
      return { ok: false, code: 'invalid_args', message: 'value must be a number' };
    }
    ran.push(action);
    return { ok: true };
  };

  /** Installing the demo plugin again replaces it and keeps it switched off, as an update does on the agent. */
  function install(): Response {
    const updated = plugins.some((p) => p.id === DEMO_PLUGIN.id);
    plugins = [...plugins.filter((p) => p.id !== DEMO_PLUGIN.id), { ...DEMO_PLUGIN }];
    const diff = { addedHosts: updated ? ['example.com:443'] : [], removedHosts: [], addedReads: [], addedActions: [], nowRunsCode: false };
    return json(200, { id: DEMO_PLUGIN.id, updated, review: DEMO_PLUGIN, diff });
  }

  const handle: AutomationMock['handle'] = (path, method, init) => {
    const test = /^\/api\/rules\/([^/]+)\/test$/.exec(path);
    if (test && method === 'POST') {
      const id = decodeURIComponent(test[1] ?? '');
      if (id !== 'rule_1') return json(404, { error: 'unknown rule' });
      return json(200, { wouldFire: false, conditions: [true, null], ran: false, errors: [] });
    }
    if (path === '/api/rules/pause' && method === 'POST') {
      const minutes = bodyOf(init).minutes;
      pausedUntil = typeof minutes === 'number' && minutes > 0 ? now() + minutes * 60_000 : null;
      onRulesState();
      return json(200, { ok: true });
    }

    if (path === '/api/webhooks' && method === 'GET') return json(200, webhooks());
    if (path === '/api/webhooks' && method === 'PUT') {
      const b = bodyOf(init);
      if (typeof b.requireKey === 'boolean') requireKey = b.requireKey;
      if (typeof b.lanEnabled === 'boolean') lanEnabled = b.lanEnabled;
      return json(200, webhooks());
    }
    if (path === '/api/webhooks/key' && method === 'POST') {
      keySet = true;
      return json(200, { key: 'wh_demo_0123456789abcdef' });
    }

    if (path === '/api/plugins' && method === 'GET') return json(200, { plugins, running: plugins.filter((p) => p.enabled).map((p) => p.id) });
    if (path === '/api/plugins/install' && method === 'POST') {
      const p = bodyOf(init).path;
      if (typeof p !== 'string' || !/(^|[\\/])obs$/i.test(p.trim())) return json(422, { error: 'there is no plugin.toml in that folder' });
      return install();
    }
    if (path === '/api/plugins/install-zip' && method === 'POST') {
      const size = init?.body instanceof Blob ? init.body.size : 0;
      if (size === 0) return json(422, { error: 'the file is not a zip archive' });
      return install();
    }
    const pl = /^\/api\/plugins\/([^/]+)(?:\/(enable|disable))?$/.exec(path);
    if (pl) {
      const id = decodeURIComponent(pl[1] ?? '');
      const found = plugins.find((x) => x.id === id);
      if (!found) return json(404, { error: 'no plugin with this id' });
      if (pl[2] === undefined && method === 'DELETE') {
        plugins = plugins.filter((x) => x.id !== id);
        return new Response(null, { status: 204 });
      }
      if (pl[2] === 'disable' && method === 'POST') {
        plugins = plugins.map((x) => (x.id === id ? { ...x, enabled: false } : x));
        return new Response(null, { status: 204 });
      }
      if (pl[2] === 'enable' && method === 'POST') {
        if (bodyOf(init).hash !== found.hash) return json(409, { error: 'the plugin changed since it was reviewed; open the review again' });
        const next = { ...found, enabled: true, approved: true, disabledReason: null };
        plugins = plugins.map((x) => (x.id === id ? next : x));
        return json(200, next);
      }
    }

    if (path === '/api/fonts' && method === 'GET') return json(200, { fonts });
    const font = /^\/api\/fonts\/([^/]+)(\/delete)?$/.exec(path);
    if (font && method === 'POST') {
      const id = decodeURIComponent(font[1] ?? '');
      if (font[2]) {
        fonts = fonts.filter((f) => f.id !== id);
        return json(200, {});
      }
      const size = init?.body instanceof Blob ? init.body.size : 0;
      if (size === 0 || size > 4 * 1024 * 1024) return json(400, { error: 'invalid_font' });
      fonts = [...fonts.filter((f) => f.id !== id), { id, family: id, bytes: size }];
      return json(200, {});
    }
    return null;
  };

  return {
    handle,
    act,
    ran,
    rulesState,
    push: (key, value, at = now()) => {
      values = [...values.filter((v) => v.key !== key), { key, value, updatedAt: at }];
    }
  };
}
