import type { FetchFn } from './api';

// An in-memory stand-in for the agent, used only when the user chooses "Preview with demo data".
// It follows the same rules as the real endpoints: session cookie bootstrap and If-Match revisions.

interface Entry {
  revision: number;
  data: unknown;
}

export interface MockAgent {
  fetch: FetchFn;
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

export function createMockAgent(): MockAgent {
  const store = new Map<string, Entry>();
  store.set('layouts/default', { revision: 1, data: { schema: 1, home: 'home', pages: [] } });

  const view = (entry: Entry) => ({ revision: `demo-${entry.revision}`, data: entry.data });

  const handler: FetchFn = async (input, init) => {
    const method = (init?.method ?? 'GET').toUpperCase();
    const url = new URL(input, 'http://demo.invalid');

    if (url.pathname === '/api/session') {
      if (method === 'POST') return json(200, {});
      return json(200, { authenticated: true, agentVersion: 'demo', demo: true });
    }

    const prefix = '/api/config/';
    if (url.pathname.startsWith(prefix)) {
      const section = url.pathname.slice(prefix.length);
      const entry = store.get(section);
      if (!entry) return json(404, { error: 'unknown section' });
      if (method === 'GET') return json(200, view(entry));
      if (method === 'PUT') {
        const headers = new Headers(init?.headers);
        const sent = headers.get('If-Match')?.replace(/"/g, '');
        if (sent !== `demo-${entry.revision}`) return json(409, view(entry));
        entry.revision += 1;
        entry.data = JSON.parse(String(init?.body ?? 'null')) as unknown;
        return json(200, view(entry));
      }
    }
    return json(404, { error: 'not found' });
  };

  return { fetch: handler };
}
