import type { SocketLike, Transport } from './types';

/** Direct WebSocket to the agent: same host as the page, or `?agent=ws://host:port/ws`. */
export function browserTransport(loc: Pick<Location, 'protocol' | 'host' | 'search'> = location): Transport {
  const proto = loc.protocol === 'https:' ? 'wss' : 'ws';
  const override = new URLSearchParams(loc.search).get('agent');
  const url = override && /^wss?:\/\//.test(override) ? override : `${proto}://${loc.host}/ws`;
  return { kind: 'browser', // A WebSocket has the members SocketLike needs; only the handler signatures differ (they receive events).
    open: () => new WebSocket(url) as unknown as SocketLike };
}
