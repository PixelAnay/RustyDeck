import { describe, expect, it } from 'vitest';
import {
  AgentUnavailableError, ApiClient, ApiError, RevisionConflictError, UnauthorizedError, isValidSection, toEtag,
  type FetchFn
} from './api';
import { createMockAgent } from './mock';
import { bootstrapSession, tokenFromHash } from './session';

interface Call { url: string; init: RequestInit | undefined }

function scripted(responses: (Response | Error)[]): { fetch: FetchFn; calls: Call[] } {
  const calls: Call[] = [];
  const queue = [...responses];
  return {
    calls,
    fetch: async (url, init) => {
      calls.push({ url, init });
      const next = queue.shift();
      if (!next) throw new Error('no scripted response');
      if (next instanceof Error) throw next;
      return next;
    }
  };
}

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

describe('ApiClient config', () => {
  it('reads a section with its revision', async () => {
    const s = scripted([json(200, { revision: 'r1', data: { a: 1 } })]);
    const got = await new ApiClient(s.fetch).getConfig<{ a: number }>('settings');
    expect(got).toEqual({ revision: 'r1', data: { a: 1 } });
    expect(s.calls[0]?.url).toBe('/api/config/settings');
    expect(s.calls[0]?.init?.method).toBe('GET');
  });

  it('sends the revision in If-Match as a quoted tag on writes', async () => {
    const s = scripted([json(200, { revision: 'r2', data: { a: 2 } })]);
    const got = await new ApiClient(s.fetch).putConfig('settings', { a: 2 }, 'r1');
    const headers = s.calls[0]?.init?.headers as Record<string, string>;
    expect(headers['If-Match']).toBe('"r1"');
    expect(s.calls[0]?.init?.method).toBe('PUT');
    expect(s.calls[0]?.init?.body).toBe('{"a":2}');
    expect(got.revision).toBe('r2');
  });

  it('raises RevisionConflictError on 409 and keeps the agent copy', async () => {
    const s = scripted([json(409, { revision: 'r9', data: { a: 9 } })]);
    const error = await new ApiClient(s.fetch).putConfig('settings', { a: 2 }, 'r1').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(RevisionConflictError);
    expect((error as RevisionConflictError).current).toEqual({ revision: 'r9', data: { a: 9 } });
  });

  it('keeps nested section paths and rejects unsafe ones before any request', async () => {
    const s = scripted([json(200, { revision: 'r', data: {} })]);
    const api = new ApiClient(s.fetch);
    await api.getConfig('layouts/default');
    expect(s.calls[0]?.url).toBe('/api/config/layouts/default');
    for (const bad of ['../secrets', 'a//b', '', 'Settings', 'a b']) {
      await expect(api.getConfig(bad)).rejects.toBeInstanceOf(ApiError);
    }
    expect(s.calls).toHaveLength(1);
  });

  it('rejects a response without revision and data', async () => {
    const s = scripted([json(200, { nope: true })]);
    await expect(new ApiClient(s.fetch).getConfig('settings')).rejects.toBeInstanceOf(ApiError);
  });
});

describe('ApiClient errors', () => {
  it('maps network failures and gateway errors to AgentUnavailableError', async () => {
    const s = scripted([new TypeError('Failed to fetch'), new Response('<html>', { status: 502 })]);
    const api = new ApiClient(s.fetch);
    await expect(api.getSession()).rejects.toBeInstanceOf(AgentUnavailableError);
    await expect(api.getSession()).rejects.toBeInstanceOf(AgentUnavailableError);
  });

  it('maps 401 and an unauthenticated session to UnauthorizedError', async () => {
    const s = scripted([
      json(401, {}),
      json(200, { authenticated: false, agentVersion: '0.1.0' })
    ]);
    const api = new ApiClient(s.fetch);
    await expect(api.getSession()).rejects.toBeInstanceOf(UnauthorizedError);
    await expect(api.getSession()).rejects.toBeInstanceOf(UnauthorizedError);
  });

  it('turns other statuses into ApiError with the status', async () => {
    const s = scripted([json(500, {})]);
    const error = await new ApiClient(s.fetch).getConfig('settings').catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(500);
  });

  it('formats entity tags without stray quotes', () => {
    expect(toEtag('abc')).toBe('"abc"');
    expect(toEtag('a"b')).toBe('"ab"');
    expect(isValidSection('layouts/kitchen-tablet')).toBe(true);
  });
});

describe('session bootstrap', () => {
  it('extracts the key from the fragment', () => {
    expect(tokenFromHash('#t=abc-123')).toBe('abc-123');
    expect(tokenFromHash('#/layout&t=xyz')).toBe('xyz');
    expect(tokenFromHash('#/layout')).toBeNull();
    expect(tokenFromHash('#t=')).toBeNull();
    expect(tokenFromHash('#t=' + 'a'.repeat(300))).toBeNull();
    expect(tokenFromHash('#t=%E0%A4%A')).toBeNull();
  });

  it('clears the fragment, posts the key once, then reads the session', async () => {
    const s = scripted([json(200, {}), json(200, { authenticated: true, agentVersion: '0.1.0' })]);
    let cleared = 0;
    const result = await bootstrapSession({ api: new ApiClient(s.fetch), hash: '#t=secret', clearFragment: () => { cleared++; } });
    expect(result).toEqual({ status: 'ready', session: { authenticated: true, agentVersion: '0.1.0', demo: false } });
    expect(cleared).toBe(1);
    expect(s.calls.map((c) => c.init?.method)).toEqual(['POST', 'GET']);
    expect(s.calls[0]?.init?.body).toBe('{"token":"secret"}');
  });

  it('skips the post when the link has no key', async () => {
    const s = scripted([json(200, { authenticated: true, agentVersion: '0.1.0' })]);
    let cleared = 0;
    const result = await bootstrapSession({ api: new ApiClient(s.fetch), hash: '#/settings', clearFragment: () => { cleared++; } });
    expect(result.status).toBe('ready');
    expect(cleared).toBe(0);
    expect(s.calls).toHaveLength(1);
  });

  it('reports unauthorized and unavailable states', async () => {
    const bad = scripted([json(401, {})]);
    expect(await bootstrapSession({ api: new ApiClient(bad.fetch), hash: '', clearFragment: () => {} })).toEqual({ status: 'unauthorized' });

    const down = scripted([new TypeError('Failed to fetch')]);
    expect(await bootstrapSession({ api: new ApiClient(down.fetch), hash: '', clearFragment: () => {} })).toEqual({
      status: 'unavailable', reason: 'Failed to fetch'
    });
  });
});

describe('demo agent', () => {
  it('serves a demo session and enforces If-Match like the real agent', async () => {
    const api = new ApiClient(createMockAgent().fetch);
    expect((await api.getSession()).demo).toBe(true);

    const first = await api.getConfig<{ pages: unknown[] }>('layouts/default');
    const saved = await api.putConfig('layouts/default', { schema: 1, pages: [] }, first.revision);
    expect(saved.revision).not.toBe(first.revision);

    await expect(api.putConfig('layouts/default', { schema: 1, pages: [] }, first.revision)).rejects.toBeInstanceOf(
      RevisionConflictError
    );
  });
});
