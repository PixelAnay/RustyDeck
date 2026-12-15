// `push.<key>` topics: the agent accepts keys of lower case letters, digits, dot, dash and underscore (docs/topics-m7.md).
const VALID = /^[a-z0-9._-]{1,64}$/;

/** The key as the agent knows it: trimmed and lower case. Null when it is empty or has characters the agent refuses. */
export function pushKey(raw: unknown): string | null {
  if (typeof raw !== 'string') return null;
  const k = raw.trim().toLowerCase();
  return VALID.test(k) ? k : null;
}