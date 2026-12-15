// What a widget needs from this computer and where to set the rest up. Pure: the components only render it.
import { WIDGET_NEEDS, explainText, capName, type Capability } from './capabilities';
import type { Need } from './catalog';
import type { MessageKey } from './i18n';
import { routes, type RouteDef, type RouteId } from './router';

export interface CapIssue {
  id: string;
  name: string;
  /** The agent's own reason, or a plain fallback. */
  reason: string;
}

export type CapStatus = { state: 'ok' } | { state: 'unavailable'; issues: CapIssue[] };

/**
 * Whether this computer can run the widget. `null` when the widget has no capability need, or when the agent has
 * not published its capabilities (the editor then claims nothing). A capability the agent does not mention is
 * not counted as missing.
 */
export function capStatus(type: string, caps: readonly Capability[] | null): CapStatus | null {
  const needs = WIDGET_NEEDS[type];
  if (!needs || !caps) return null;
  const byId = new Map(caps.map((c) => [c.id, c]));
  const issues: CapIssue[] = [];
  for (const id of needs) {
    const cap = byId.get(id);
    if (cap && !cap.available) issues.push({ id, name: capName(id), reason: explainText(cap) });
  }
  return issues.length === 0 ? { state: 'ok' } : { state: 'unavailable', issues };
}

/** The page where a need is met. Needs that are filled in on the widget itself have none. */
const NEED_ROUTE: Partial<Record<MessageKey, RouteId>> = {
  'need.plugin': 'plugins',
  'need.weather': 'settings',
  'need.actions': 'automation'
};

export function needRoute(n: Pick<Need, 'text'>): RouteDef | null {
  const id = NEED_ROUTE[n.text];
  return id ? (routes.find((r) => r.id === id) ?? null) : null;
}

export function diagnosticsRoute(): RouteDef {
  return routes.find((r) => r.id === 'diagnostics')!;
}
