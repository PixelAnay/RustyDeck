// Pure helpers for the M10 widgets. Payload shapes: docs/topics-m10.md. Every string from outside is shown as text only.
import type { AgendaEvent, CalendarAgenda, GithubCi, GithubPr, GithubState } from '@rustydeck/sdk';

/** Topics whose items the agent can open on the PC (`link.open`). */
export type LinkTopic = 'github.state' | 'feeds.items' | 'calendar.agenda';

/** How many rows of 44 px fit a widget of `h` cells. The rows are buttons, so they cannot shrink. */
export function rowsThatFit(h: number, cellPx: number): number {
  return Math.max(1, Math.floor((h * cellPx - 56) / 52));
}

const idOf = (v: unknown): string | null => (typeof v === 'string' && v !== '' ? v : null);

export interface AgendaRow {
  uid: string;
  /** Id the agent knows the event by, or null. */
  linkId: string | null;
  title: string;
  location: string | null;
  allDay: boolean;
  /** Local ms: the start of the event, or local midnight of the first day for an all-day event. */
  start: number;
  /** Local ms of the end (exclusive for all-day events). */
  end: number;
}

/** "2026-01-10" as local midnight. NaN for anything else. */
export function localDate(s: string): number {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(s);
  return m ? new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3])).getTime() : NaN;
}

export function toRow(e: AgendaEvent): AgendaRow | null {
  if (typeof e?.title !== 'string' || typeof e.start !== 'string') return null;
  const allDay = e.all_day === true;
  const start = allDay ? localDate(e.start) : Date.parse(e.start);
  if (!Number.isFinite(start)) return null;
  const rawEnd = typeof e.end === 'string' ? (allDay ? localDate(e.end) : Date.parse(e.end)) : NaN;
  const end = Number.isFinite(rawEnd) ? rawEnd : allDay ? start + 86_400_000 : start;
  return { linkId: idOf(e.id) ?? idOf(e.uid), uid: String(e.uid ?? `${e.title}@${e.start}`), title: e.title, location: e.location ?? null, allDay, start, end };
}

/** Events that have not ended yet, in the order the agent sent them (all-day first within a day, then by start). */
export function upcomingEvents(agenda: CalendarAgenda | null | undefined, now: number): AgendaRow[] {
  const out: AgendaRow[] = [];
  const seen = new Set<string>();
  for (const day of Array.isArray(agenda?.days) ? agenda.days : []) {
    for (const e of Array.isArray(day?.events) ? day.events : []) {
      const r = toRow(e);
      if (!r || r.end <= now && !(r.end === r.start && r.start >= now)) continue;
      const k = `${r.uid}|${r.start}`;
      if (seen.has(k)) continue;
      seen.add(k);
      out.push(r);
    }
  }
  return out;
}

export interface GithubRow {
  id: string;
  /** Id the agent knows the item by, or null. */
  linkId: string | null;
  kind: 'ci' | 'review' | 'mine';
  title: string;
  sub: string;
  level: 'info' | 'ok' | 'warn' | 'crit';
  at: number | null;
}

const when = (s: string | undefined): number | null => {
  const t = s ? Date.parse(s) : NaN;
  return Number.isFinite(t) ? t : null;
};

const ciLevel: Record<GithubCi['state'], GithubRow['level']> = { failing: 'crit', running: 'warn', passing: 'ok', cancelled: 'info', unknown: 'info' };

/** Failing builds first, then review requests, then my pull requests. Passing builds come last. */
export function githubRows(g: GithubState | null | undefined): GithubRow[] {
  const ci = (Array.isArray(g?.ci) ? g.ci : []).map((c): GithubRow => ({
    id: `ci:${c.repo}:${c.workflow}:${c.branch ?? ''}`,
    linkId: idOf(c.id),
    kind: 'ci',
    title: `${c.workflow}${c.branch ? ` (${c.branch})` : ''}: ${c.state}`,
    sub: c.repo,
    level: ciLevel[c.state] ?? 'info',
    at: when(c.created)
  }));
  const pr = (kind: 'review' | 'mine', list: GithubPr[] | undefined): GithubRow[] =>
    (Array.isArray(list) ? list : []).map((p) => ({
      id: `${kind}:${p.repo}#${p.number}`,
      linkId: idOf(p.id),
      kind,
      title: p.title,
      sub: `${p.repo}#${p.number}${p.author && kind === 'review' ? ` - ${p.author}` : ''}${p.draft ? ' - draft' : ''}`,
      level: kind === 'review' ? 'warn' : 'info',
      at: when(p.updated)
    }));
  const bad = ci.filter((c) => c.level === 'crit' || c.level === 'warn');
  const good = ci.filter((c) => c.level !== 'crit' && c.level !== 'warn');
  return [...bad, ...pr('review', g?.review_requests), ...pr('mine', g?.my_prs), ...good];
}
