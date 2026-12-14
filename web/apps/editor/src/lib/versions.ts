// Version history of the layout file, kept in this browser (localStorage). The agent keeps its own copies in
// `state/history/` (BLUEPRINT.md 14.2) but exposes no endpoint for them yet; see the handover notes.
import type { EDoc } from './layout';
import { serializeLayout } from './layout';

export interface Version {
  /** Epoch milliseconds of the newest save folded into this entry. */
  at: number;
  /** The JSON that was saved, as sent to the agent. */
  layout: Record<string, unknown>;
}

export const MAX_VERSIONS = 20;
/** Saves closer together than this share one entry, so a minute of dragging is not twenty versions. */
export const FOLD_MS = 60_000;

export interface KeyValueStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function isVersion(v: unknown): v is Version {
  return (
    typeof v === 'object' &&
    v !== null &&
    typeof (v as Version).at === 'number' &&
    typeof (v as Version).layout === 'object' &&
    (v as Version).layout !== null
  );
}

export class VersionStore {
  constructor(
    private readonly storage: KeyValueStorage | null,
    private readonly key: string,
    private readonly now: () => number = Date.now
  ) {}

  /** Newest first. */
  list(): Version[] {
    if (!this.storage) return [];
    try {
      const raw = this.storage.getItem(this.key);
      const parsed: unknown = raw ? JSON.parse(raw) : [];
      return Array.isArray(parsed) ? parsed.filter(isVersion) : [];
    } catch {
      return [];
    }
  }

  /** Records a saved layout. Returns the new list. Identical consecutive layouts are not stored twice. */
  record(doc: EDoc): Version[] {
    const layout = serializeLayout(doc);
    const list = this.list();
    const at = this.now();
    const head = list[0];
    if (head && JSON.stringify(head.layout) === JSON.stringify(layout)) return list;
    const entry: Version = { at, layout };
    const next = head && at - head.at < FOLD_MS ? [entry, ...list.slice(1)] : [entry, ...list];
    const trimmed = next.slice(0, MAX_VERSIONS);
    this.write(trimmed);
    return trimmed;
  }

  private write(list: Version[]): void {
    if (!this.storage) return;
    try {
      this.storage.setItem(this.key, JSON.stringify(list));
    } catch {
      // Quota or private mode: history is a convenience, so a failed write is dropped on purpose.
    }
  }
}
