// Widget plugin sandbox (BLUEPRINT.md 16.1 and 16.5). The plugin runs in an iframe with `sandbox="allow-scripts"` only, so it
// has an opaque origin: no cookies, no storage, no access to the panel DOM or to the agent. Its CSP is `default-src 'none'`,
// so it cannot load anything or open connections. The only way out is postMessage to the host in this file, which checks every
// message against what the widget declared (topics it may read, actions it may call).
//
// Known limit: a script can still navigate its own frame to a URL, which CSP cannot stop in this browser generation. The host
// removes the frame when it sees a second load, but one request can leave. That is why `reads` is shown for review.

export const MAX_HTML_BYTES = 200_000;
/** BLUEPRINT.md 16.5: messages from the frame are capped at 16 KB and 20 per second. */
export const MAX_MESSAGE_CHARS = 16_000;
export const MAX_TOPICS = 16;
export const MESSAGES_PER_SECOND = 20;
/** The panel strings a plugin can read with ustydeck.t(key). Anything else comes back as the key. */
export const PLUGIN_STRINGS = ['common.noData', 'common.close', 'frame.loading'] as const;

export function parseList(v: unknown): string[] {
  const parts = Array.isArray(v) ? v : typeof v === 'string' ? v.split(/[\s,]+/) : [];
  return parts.filter((p): p is string => typeof p === 'string' && p.trim() !== '').map((p) => p.trim());
}

/** Exact match, or a trailing `*` as in `sys.*`. A bare `*` is not accepted. */
export function allowed(list: readonly string[], id: string): boolean {
  return list.some((p) => p === id || (p.length > 1 && p.endsWith('*') && id.startsWith(p.slice(0, -1))));
}

const SAFE_CSS = /^[#\w(),.%' -]{1,120}$/;
export function themeCss(vars: Record<string, string>): string {
  const lines = Object.entries(vars).filter(([k, v]) => /^--[\w-]+$/.test(k) && SAFE_CSS.test(v)).map(([k, v]) => `${k}:${v}`);
  return `:root{${lines.join(';')}}`;
}

const CLIENT = `(function(){var P=parent,opts={},sz={w:1,h:1,cellPx:64,orientation:'landscape'},str={},subs={},init=[],szs=[],pend={},n=0;
function post(m){m.rd=1;P.postMessage(m,'*')}
window.rustydeck={options:function(){return opts},size:function(){return sz},
t:function(k){return Object.prototype.hasOwnProperty.call(str,k)?str[k]:k},
attention:function(on){post({t:'att',on:!!on})},
on:function(k,a,b){if(k==='topic'){(subs[a]=subs[a]||[]).push(b);post({t:'sub',topic:a})}else if(k==='init'){init.push(a);if(window.__rdInit)a(opts)}else if(k==='size'){szs.push(a)}},
act:function(a,g){return new Promise(function(r){var i=++n;pend[i]=r;post({t:'act',id:i,action:a,args:g})})}};
addEventListener('message',function(e){if(e.source!==P)return;var m=e.data;if(!m||m.rd!==1)return;
if(m.t==='init'){opts=m.options||{};if(m.size)sz=m.size;str=m.strings||{};window.__rdInit=1;init.forEach(function(f){f(opts)})}
else if(m.t==='size'){sz=m.size;szs.forEach(function(f){f(sz)})}
else if(m.t==='topic'){(subs[m.topic]||[]).forEach(function(f){f(m.state)})}
else if(m.t==='res'){var r=pend[m.id];delete pend[m.id];if(r)r({ok:!!m.ok,error:m.error})}});
post({t:'ready'})})();`;
/** The whole document of the frame. The CSP meta comes first, so nothing the plugin writes can loosen it. */
export function buildDoc(html: string, theme: Record<string, string> = {}): string {
  const csp = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";
  return (
    `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}">` +
    `<meta name="referrer" content="no-referrer"><style>${themeCss(theme)}html,body{margin:0;height:100%;background:transparent;color:var(--text,#eee);font:14px system-ui,sans-serif}</style>` +
    `<script>${CLIENT}</script></head><body>${html}</body></html>`
  );
}

export interface HostEnv {
  /** Posts to the frame. */
  post(msg: Record<string, unknown>): void;
  topic(id: string, cb: (state: unknown) => void): () => void;
  act(action: string, args: unknown): Promise<{ ok: boolean; error?: { message: string } }>;
  options(): Record<string, unknown>;
  size(): Record<string, unknown>;
  strings(): Record<string, string>;
  attention(on: boolean): void;
  reads: readonly string[];
  actions: readonly string[];
  now?: () => number;
}

/** Handles the messages of one frame. `message(data)` must only be called for events whose `source` is the frame's window. */
export function createHost(env: HostEnv): { message(data: unknown): void; size(): void; dispose(): void } {
  const now = env.now ?? Date.now;
  const subs = new Map<string, () => void>();
  let windowStart = 0;
  let count = 0;
  return {
    message(data) {
      if (data === null || typeof data !== 'object') return;
      const m = data as Record<string, unknown>;
      if (m.rd !== 1 || typeof m.t !== 'string') return;
      if (JSON.stringify(m).length > MAX_MESSAGE_CHARS) return;
      // One budget for every message, so a plugin cannot flood the panel with subscriptions or attention flips either.
      const t = now();
      if (t - windowStart >= 1000) {
        windowStart = t;
        count = 0;
      }
      const limited = ++count > MESSAGES_PER_SECOND;
      if (m.t === 'act') {
        const id = m.id;
        if (typeof id !== 'number') return;
        const reply = (ok: boolean, message?: string): void => env.post({ rd: 1, t: 'res', id, ok, ...(message ? { error: { message } } : {}) });
        if (limited) return reply(false, 'rate_limited');
        if (typeof m.action !== 'string' || !allowed(env.actions, m.action)) return reply(false, 'not_declared');
        void env.act(m.action, m.args).then(
          (r) => reply(r.ok, r.error?.message),
          () => reply(false, 'failed')
        );
        return;
      }
      if (limited) return;
      if (m.t === 'ready') {
        env.post({ rd: 1, t: 'init', options: env.options(), size: env.size(), strings: env.strings() });
      } else if (m.t === 'sub') {
        const id = m.topic;
        if (typeof id !== 'string' || subs.has(id) || subs.size >= MAX_TOPICS || !allowed(env.reads, id)) return;
        subs.set(id, env.topic(id, (state) => env.post({ rd: 1, t: 'topic', topic: id, state })));
      } else if (m.t === 'att') {
        if (typeof m.on === 'boolean') env.attention(m.on);
      }
    },
    size() {
      env.post({ rd: 1, t: 'size', size: env.size() });
    },
    dispose() {
      for (const off of subs.values()) off();
      subs.clear();
      env.attention(false);
    }
  };
}
