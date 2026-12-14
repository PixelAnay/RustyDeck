// Applies snap/patch messages with revision checks. Pure logic, no DOM.
export type Json = unknown;

export type ServerMsg =
  | { t: 'welcome'; agent: string; host: string }
  | { t: 'snap'; topic: string; rev: number; data: Json }
  | { t: 'patch'; topic: string; base: number; rev: number; data: Json }
  | { t: 'gone'; topic: string; reason: string }
  | { t: 'res'; req: number; ok: boolean }
  | { t: 'bye'; reason: string };

export function applyPatch(target: Json, patch: Json): Json {
  if (patch === null || typeof patch !== 'object' || Array.isArray(patch)) return patch;
  const base: Record<string, Json> =
    target !== null && typeof target === 'object' && !Array.isArray(target)
      ? { ...(target as Record<string, Json>) }
      : {};
  for (const [k, v] of Object.entries(patch as Record<string, Json>)) {
    if (v === null) delete base[k];
    else base[k] = applyPatch(base[k], v);
  }
  return base;
}

export interface TopicEntry {
  rev: number;
  data: Json;
}

export class TopicStore {
  topics = new Map<string, TopicEntry>();
  /** Called when a revision gap needs a fresh snapshot. */
  constructor(private resync: (topic: string) => void) {}

  /** Returns the topic that changed, or null. */
  handle(msg: ServerMsg): string | null {
    if (msg.t === 'snap') {
      this.topics.set(msg.topic, { rev: msg.rev, data: msg.data });
      return msg.topic;
    }
    if (msg.t === 'patch') {
      const cur = this.topics.get(msg.topic);
      if (!cur || cur.rev !== msg.base) {
        this.resync(msg.topic);
        return null;
      }
      this.topics.set(msg.topic, { rev: msg.rev, data: applyPatch(cur.data, msg.data) });
      return msg.topic;
    }
    if (msg.t === 'gone') {
      this.topics.delete(msg.topic);
      return msg.topic;
    }
    return null;
  }
}
