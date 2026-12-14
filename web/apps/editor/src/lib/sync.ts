// Debounced, revision-checked writes of the layout (BLUEPRINT.md 11.4, 14.2). No DOM and no Svelte here, so the
// conflict rules can be tested with fake timers and a fake agent.
import { RevisionConflictError, type Versioned } from './api';
import { serializeLayout, type EDoc } from './layout';

export type SaveState = 'saved' | 'pending' | 'saving' | 'error' | 'conflict';

export interface SyncDeps {
  put: (data: Record<string, unknown>, revision: string) => Promise<Versioned<unknown>>;
  fetchCurrent: () => Promise<Versioned<unknown>>;
  onState: (state: SaveState) => void;
  /** A save went through. `doc` is what was written. */
  onSaved: (doc: EDoc, revision: string) => void;
  debounceMs?: number;
}

const same = (a: unknown, b: unknown): boolean => JSON.stringify(a) === JSON.stringify(b);

export class LayoutSync {
  private revision: string;
  private latest: EDoc | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private inFlight = false;
  private dirty = false;
  private state: SaveState = 'saved';
  /** The agent's copy while a conflict waits for the user's decision. */
  theirs: Versioned<unknown> | null = null;

  constructor(
    private readonly deps: SyncDeps,
    revision: string
  ) {
    this.revision = revision;
  }

  get current(): SaveState {
    return this.state;
  }
  get currentRevision(): string {
    return this.revision;
  }

  private set(state: SaveState): void {
    if (this.state === state) return;
    this.state = state;
    this.deps.onState(state);
  }

  /** Queues `doc` for saving after the debounce delay. Later calls replace earlier ones. */
  schedule(doc: EDoc): void {
    this.latest = doc;
    if (this.state === 'conflict') return;
    this.set(this.inFlight ? 'saving' : 'pending');
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.flush();
    }, this.deps.debounceMs ?? 300);
  }

  /** Writes now. Safe to call while a write is running: the newest document is written right after it. */
  async flush(): Promise<void> {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    if (this.latest === null) return;
    if (this.inFlight) {
      this.dirty = true;
      return;
    }
    if (this.state === 'conflict') return;
    this.inFlight = true;
    this.set('saving');
    const doc = this.latest;
    try {
      const saved = await this.deps.put(serializeLayout(doc), this.revision);
      this.revision = saved.revision;
      if (this.latest === doc) this.latest = null;
      this.deps.onSaved(doc, saved.revision);
      this.inFlight = false;
      if (this.dirty || this.latest !== null) {
        this.dirty = false;
        await this.flush();
        return;
      }
      this.set('saved');
    } catch (error) {
      this.inFlight = false;
      this.dirty = false;
      if (error instanceof RevisionConflictError) await this.onConflict(error, doc);
      else this.set('error');
    }
  }

  private async onConflict(error: RevisionConflictError, mine: EDoc): Promise<void> {
    let current: Versioned<unknown> | null = error.current;
    if (current === null) {
      try {
        current = await this.deps.fetchCurrent();
      } catch {
        this.set('error');
        return;
      }
    }
    // The agent already holds exactly what we wanted to write: only the revision moved. Carry on.
    if (same(current.data, serializeLayout(mine))) {
      this.revision = current.revision;
      this.latest = null;
      this.set('saved');
      return;
    }
    this.theirs = current;
    this.latest = this.latest ?? mine;
    this.set('conflict');
  }

  /** The user keeps their own version: it is written on top of the agent's current revision. */
  async keepMine(): Promise<void> {
    if (!this.theirs) return;
    this.revision = this.theirs.revision;
    this.theirs = null;
    this.state = 'pending';
    await this.flush();
  }

  /** The user takes the agent's version. Returns it so the caller can load it; our unsaved edits are dropped. */
  takeTheirs(): Versioned<unknown> | null {
    const theirs = this.theirs;
    if (!theirs) return null;
    this.revision = theirs.revision;
    this.theirs = null;
    this.latest = null;
    this.set('saved');
    return theirs;
  }

  dispose(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }
}
