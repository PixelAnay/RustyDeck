// Pure helpers for the AI session widgets (ai-claude-code, ai-codex). Payloads: docs/PLUGINS.md section 10.
// Everything from the plugin is untrusted text: widgets bind it as text only.
export type AiPlugin = 'ai-claude-code' | 'ai-codex';
export type AiStatus = 'idle' | 'tool' | 'waiting' | 'working';

export interface AiRow {
  id: string;
  project: string;
  model: string | null;
  status: AiStatus | null;
  lastTool: string | null;
  /** Local ms, or null when unknown. */
  updatedMs: number | null;
}

const STATUSES: readonly string[] = ['idle', 'tool', 'waiting', 'working'];

function rec(v: unknown): Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}

const str = (v: unknown): string | null => (typeof v === 'string' && v.trim() !== '' ? v : null);

/** Unix time as the plugin gives it: milliseconds, but seconds are accepted too. */
export function toMs(v: unknown): number | null {
  if (typeof v !== 'number' || !Number.isFinite(v) || v <= 0) return null;
  return v < 1e11 ? v * 1000 : v;
}

export function aiRows(payload: unknown): AiRow[] {
  const list = rec(payload).sessions;
  const out: AiRow[] = [];
  for (const raw of Array.isArray(list) ? list : []) {
    const s = rec(raw);
    const id = str(s.id);
    if (!id) continue;
    out.push({
      id,
      project: str(s.project) ?? id,
      model: str(s.model),
      status: typeof s.status === 'string' && STATUSES.includes(s.status) ? (s.status as AiStatus) : null,
      lastTool: str(s.lastTool),
      updatedMs: toMs(s.updatedAt)
    });
  }
  // Sessions that wait for you first, then the most recent.
  return out.sort((a, b) => Number(b.status === 'waiting') - Number(a.status === 'waiting') || (b.updatedMs ?? 0) - (a.updatedMs ?? 0));
}

export interface AiQuota {
  /** 0 to 100, or null when the plugin has no limit to compare with. */
  percent: number | null;
  /** Window label parameters for the text. */
  hours: number | null;
  tokens: number | null;
  resetsMs: number | null;
  estimate: boolean;
}

const pct = (v: unknown): number | null => (typeof v === 'number' && Number.isFinite(v) ? Math.max(0, Math.min(100, v)) : null);

/** Claude Code: an estimate from the logs. Codex: the figure Codex wrote (primary window). */
export function aiQuota(plugin: AiPlugin, payload: unknown): AiQuota | null {
  const q = rec(payload);
  if (Object.keys(q).length === 0) return null;
  if (plugin === 'ai-codex') {
    // Codex writes a primary and a secondary window. The secondary one stands in when the primary has no figure.
    const first = rec(q.primary);
    const p = pct(first.usedPercent) === null ? rec(q.secondary) : first;
    const percent = pct(p.usedPercent);
    if (percent === null) return null;
    const minutes = typeof p.windowMinutes === 'number' && p.windowMinutes > 0 ? p.windowMinutes : null;
    return { percent, hours: minutes === null ? null : Math.round((minutes / 60) * 10) / 10, tokens: null, resetsMs: toMs(p.resetsAt), estimate: false };
  }
  const tokens = typeof q.counted === 'number' && Number.isFinite(q.counted) ? q.counted : null;
  const hours = typeof q.windowHours === 'number' && q.windowHours > 0 ? q.windowHours : null;
  const percent = pct(q.percent);
  if (percent === null && tokens === null) return null;
  return { percent, hours, tokens, resetsMs: toMs(q.resetsAt), estimate: true };
}