// Webhooks (BLUEPRINT.md 17.1): other programs push values to the agent, widgets and rules read them.
import { t, type MessageKey } from './i18n';

export interface PushValue {
  key: string;
  /** Shown as text. Long values are cut by the screen, not here. */
  value: string;
  /** Unix milliseconds of the last write. */
  updatedAt: number;
}

export interface WebhookState {
  /** Whether callers must send the webhook key even from this computer. */
  requireKey: boolean;
  /** Whether other devices on the network may call the webhook routes at all. */
  lanEnabled: boolean;
  /** True when a key exists. The key itself never reaches the editor. */
  keySet: boolean;
  values: PushValue[];
}

export function parseWebhooks(body: unknown): WebhookState | null {
  if (typeof body !== 'object' || body === null) return null;
  const r = body as Record<string, unknown>;
  if (typeof r.requireKey !== 'boolean' || !Array.isArray(r.values)) return null;
  const values: PushValue[] = [];
  for (const raw of r.values) {
    const v = raw as Record<string, unknown> | null;
    if (!v || typeof v.key !== 'string' || typeof v.updatedAt !== 'number') continue;
    // A value that ran out of time is null on the agent: show it empty, not as the word null.
    const value = typeof v.value === 'string' ? v.value : v.value === null || v.value === undefined ? '' : JSON.stringify(v.value);
    values.push({ key: v.key, value, updatedAt: v.updatedAt });
  }
  return { requireKey: r.requireKey, lanEnabled: r.lanEnabled === true, keySet: r.keySet === true, values };
}

/** Push keys: lower case a to z, 0 to 9, dot, dash, underscore, 1 to 64 characters (the agent's rule). */
export const KEY_PATTERN = /^[a-z0-9._-]{1,64}$/;

export interface Example {
  id: 'curl' | 'powershell' | 'homeassistant';
  title: MessageKey;
  code: string;
}

/**
 * Copy and paste snippets. `base` is the address programs on this computer use, `key` the example key name.
 * The webhook key itself is never inserted: a placeholder stands in, so a screenshot cannot leak it.
 */
export function buildExamples(base: string, key: string, requireKey: boolean): Example[] {
  const url = `${base.replace(/\/+$/, '')}/api/push/${key}`;
  const header = requireKey ? ['Authorization: Bearer YOUR_WEBHOOK_KEY'] : [];
  const curl = [`curl -X POST "${url}"`, ...header.map((h) => `  -H "${h}"`), `  -H "Content-Type: application/json"`, `  -d "{\\"value\\": \\"42\\"}"`].join(' \\\n');
  const psHeaders = requireKey ? `-Headers @{ Authorization = 'Bearer YOUR_WEBHOOK_KEY' } ` : '';
  const powershell = `Invoke-RestMethod -Method Post -Uri '${url}' ${psHeaders}-ContentType 'application/json' -Body '{"value":"42"}'`;
  const ha = [
    'rest_command:',
    '  rustydeck_push:',
    `    url: "${url}"`,
    '    method: POST',
    ...(requireKey ? ['    headers:', '      Authorization: "Bearer YOUR_WEBHOOK_KEY"'] : []),
    '    content_type: "application/json"',
    `    payload: '{"value": "{{ value }}"}'`
  ].join('\n');
  return [
    { id: 'curl', title: 'wh.ex.curl', code: curl },
    { id: 'powershell', title: 'wh.ex.powershell', code: powershell },
    { id: 'homeassistant', title: 'wh.ex.ha', code: ha }
  ];
}

/** "just now", "5 s ago", "3 min ago", "2 h ago", "4 d ago". */
export function ageText(updatedAt: number, now: number): string {
  const secs = Math.max(0, Math.round((now - updatedAt) / 1000));
  if (secs < 5) return t('wh.age.now');
  if (secs < 60) return t('wh.age.s', { n: secs });
  if (secs < 3600) return t('wh.age.min', { n: Math.floor(secs / 60) });
  if (secs < 86400) return t('wh.age.h', { n: Math.floor(secs / 3600) });
  return t('wh.age.d', { n: Math.floor(secs / 86400) });
}
