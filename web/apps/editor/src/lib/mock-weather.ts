// The `weather` section and the place search of the demo agent: the same checks as the real agent
// (docs/topics-weather.md, crates/rustydeck-agent/src/weather.rs). No request leaves the page.
const PLACES = [
  { name: 'Oslo', region: 'Oslo', country: 'Norway', lat: 59.91, lon: 10.75 },
  { name: 'Osnabr\u00fcck', region: 'Lower Saxony', country: 'Germany', lat: 52.28, lon: 8.04 },
  { name: 'Oslo', region: 'Minnesota', country: 'United States', lat: 48.2, lon: -97.13 },
  { name: 'Berlin', region: 'Berlin', country: 'Germany', lat: 52.52, lon: 13.41 },
  { name: 'Berlin', region: 'New Hampshire', country: 'United States', lat: 44.47, lon: -71.18 },
  { name: 'Lisbon', region: 'Lisbon', country: 'Portugal', lat: 38.72, lon: -9.14 }
];

/** Searching for this text makes the demo agent answer 502, as when Open-Meteo cannot be reached. */
export const DEMO_OFFLINE_QUERY = 'offline';

/** Returns the reason a body is refused, or null when the agent would accept it. */
export function weatherProblem(data: unknown): string | null {
  if (data === null || typeof data !== 'object' || Array.isArray(data)) return 'the body must be a JSON object';
  const o = data as Record<string, unknown>;
  for (const key of Object.keys(o)) {
    if (!['schema', 'enabled', 'place'].includes(key)) return `unknown weather setting \`${key}\``;
  }
  if ('enabled' in o && typeof o.enabled !== 'boolean') return '`enabled` must be true or false';
  if ('place' in o) {
    const p = o.place as Record<string, unknown> | null;
    if (p === null || typeof p !== 'object') return '`place` must be a table';
    if (typeof p.name !== 'string' || p.name.length < 1 || p.name.length > 80) return '`place.name` must be 1 to 80 characters';
    if (typeof p.lat !== 'number' || !(p.lat >= -90 && p.lat <= 90)) return '`place.lat` must be a number from -90 to 90';
    if (typeof p.lon !== 'number' || !(p.lon >= -180 && p.lon <= 180)) return '`place.lon` must be a number from -180 to 180';
  }
  return null;
}

/** Answers GET /api/weather/search?q= . */
export function weatherSearch(q: string): { status: number; body: unknown } {
  const text = q.trim();
  if (text.length < 2 || text.length > 80) return { status: 400, body: { error: 'invalid', message: 'q must be 2 to 80 characters' } };
  if (text.toLowerCase() === DEMO_OFFLINE_QUERY) return { status: 502, body: { error: 'upstream', message: 'Open-Meteo could not be reached' } };
  const needle = text.toLowerCase();
  return { status: 200, body: PLACES.filter((p) => p.name.toLowerCase().includes(needle)).slice(0, 8) };
}
