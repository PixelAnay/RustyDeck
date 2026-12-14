import { t, type MessageKey } from './i18n';

export interface RouteDef {
  id: RouteId;
  path: string;
  label: MessageKey;
}

export type RouteId = 'layout' | 'widgets' | 'devices' | 'automation' | 'plugins' | 'settings' | 'diagnostics' | 'welcome';

export const routes: readonly RouteDef[] = [
  { id: 'layout', path: '/layout', label: 'nav.layout' },
  { id: 'widgets', path: '/widgets', label: 'nav.widgets' },
  { id: 'devices', path: '/devices', label: 'nav.devices' },
  { id: 'automation', path: '/automation', label: 'nav.automation' },
  { id: 'plugins', path: '/plugins', label: 'nav.plugins' },
  { id: 'settings', path: '/settings', label: 'nav.settings' },
  { id: 'diagnostics', path: '/diagnostics', label: 'nav.diagnostics' }
];

export const DEFAULT_ROUTE: RouteDef = routes[0]!;

/** The first-run flow. It has a route but no entry in the section bar: it is a guide, not a section. */
export const welcomeRoute: RouteDef = { id: 'welcome', path: '/welcome', label: 'welcome.title' };
export const WELCOME_HASH = '#' + welcomeRoute.path;

export type Resolved =
  | { kind: 'route'; route: RouteDef }
  | { kind: 'not-found'; path: string };

/**
 * Turns a location hash into a route. An empty hash, or a hash that only carries the
 * session key (`#t=...`, see BLUEPRINT.md 10.3), means the default route.
 */
export function resolveHash(hash: string): Resolved {
  const raw = hash.startsWith('#') ? hash.slice(1) : hash;
  if (raw === '' || raw === '/' || /^t=/.test(raw)) return { kind: 'route', route: DEFAULT_ROUTE };
  const noQuery = raw.split('?')[0] ?? '';
  const path = '/' + noQuery.replace(/^\/+/, '').replace(/\/+$/, '');
  const route = [...routes, welcomeRoute].find((r) => r.path === path);
  return route ? { kind: 'route', route } : { kind: 'not-found', path };
}

/** True when the address names no page: the first load of the editor, before the user went anywhere. */
export function isDefaultHash(hash: string): boolean {
  const raw = hash.startsWith('#') ? hash.slice(1) : hash;
  return raw === '' || raw === '/' || /^t=/.test(raw);
}

export function hrefFor(route: RouteDef): string {
  return '#' + route.path;
}

export function labelFor(route: RouteDef): string {
  return t(route.label);
}
