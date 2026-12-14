import { describe, expect, it } from 'vitest';
import { DEFAULT_ROUTE, hrefFor, resolveHash, routes } from './router';

describe('resolveHash', () => {
  it('maps an empty hash and the bare root to the default route', () => {
    for (const hash of ['', '#', '#/']) {
      expect(resolveHash(hash)).toEqual({ kind: 'route', route: DEFAULT_ROUTE });
    }
  });

  it('treats a session-key fragment as the default route', () => {
    expect(resolveHash('#t=abc123')).toEqual({ kind: 'route', route: DEFAULT_ROUTE });
  });

  it('resolves every declared route from its own href', () => {
    expect(routes.map((r) => r.id)).toEqual([
      'layout', 'widgets', 'devices', 'automation', 'plugins', 'settings', 'diagnostics'
    ]);
    for (const route of routes) {
      expect(resolveHash(hrefFor(route))).toEqual({ kind: 'route', route });
    }
  });

  it('ignores trailing slashes and query strings', () => {
    expect(resolveHash('#/settings/')).toMatchObject({ kind: 'route', route: { id: 'settings' } });
    expect(resolveHash('#/devices?x=1')).toMatchObject({ kind: 'route', route: { id: 'devices' } });
  });

  it('reports unknown paths with the normalized path', () => {
    expect(resolveHash('#/nope')).toEqual({ kind: 'not-found', path: '/nope' });
    expect(resolveHash('#/layout/extra')).toEqual({ kind: 'not-found', path: '/layout/extra' });
  });

  it('is case sensitive so URLs stay predictable', () => {
    expect(resolveHash('#/Layout').kind).toBe('not-found');
  });
});
