// Saves one config section while the owner keeps editing. One PUT at a time with If-Match; an edit made while a PUT is
// in flight goes out right after it with the new revision, and is never overwritten by the older response.
import { RevisionConflictError, type Versioned } from './api';
import { reasonOf } from './devices/errors';
import { t } from './i18n';

export type SaveState = 'saved' | 'pending' | 'saving' | 'error';

export interface SectionSaverHooks<T> {
  /** The latest local copy (edits included), or null before the first load. */
  current(): Versioned<T> | null;
  /** Replace the local copy: the agent's response, or the same data with a newer revision. */
  replace(next: Versioned<T>): void;
  put(data: T, revision: string): Promise<Versioned<T>>;
  /** Reload from the agent after a conflict. */
  reload(): Promise<void>;
  status(state: SaveState, errorText: string): void;
}

export class SectionSaver<T> {
  private flushing = false;
  private dirty = false;
  constructor(private readonly hooks: SectionSaverHooks<T>) {}

  /** Call after the local copy changed. */
  async changed(): Promise<void> {
    this.dirty = true;
    await this.flush();
  }

  async flush(): Promise<void> {
    if (this.flushing) return;
    this.flushing = true;
    try {
      while (this.dirty) {
        const sent = this.hooks.current();
        if (!sent) break;
        this.dirty = false;
        this.hooks.status('saving', '');
        try {
          const saved = await this.hooks.put(sent.data, sent.revision);
          if (this.dirty) {
            const now = this.hooks.current();
            this.hooks.replace({ revision: saved.revision, data: now ? now.data : saved.data });
          } else {
            this.hooks.replace(saved);
            this.hooks.status('saved', '');
          }
        } catch (error) {
          this.dirty = false;
          if (error instanceof RevisionConflictError) {
            this.hooks.status('error', t('api.conflict'));
            await this.hooks.reload();
          } else {
            this.hooks.status('error', t('auto.err.save', { reason: reasonOf(error) }));
          }
        }
      }
    } finally {
      this.flushing = false;
    }
  }
}
