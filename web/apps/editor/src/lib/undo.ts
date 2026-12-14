// Undo and redo over whole-document snapshots. One gesture is one step: edits that share a `merge` key and arrive
// within `mergeMs` of each other (typing in one field, nudging with the arrow keys) replace the newest step.

export interface UndoOptions {
  limit?: number;
  mergeMs?: number;
  now?: () => number;
}

export class UndoStack<T> {
  private past: T[] = [];
  private future: T[] = [];
  private current: T;
  private lastKey: string | null = null;
  private lastAt = 0;
  private readonly limit: number;
  private readonly mergeMs: number;
  private readonly now: () => number;

  constructor(initial: T, options: UndoOptions = {}) {
    this.current = initial;
    this.limit = options.limit ?? 100;
    this.mergeMs = options.mergeMs ?? 700;
    this.now = options.now ?? Date.now;
  }

  get value(): T {
    return this.current;
  }
  get canUndo(): boolean {
    return this.past.length > 0;
  }
  get canRedo(): boolean {
    return this.future.length > 0;
  }
  get depth(): { undo: number; redo: number } {
    return { undo: this.past.length, redo: this.future.length };
  }

  /** Records `next` as the new state. Returns false (and records nothing) when `same` says nothing changed. */
  commit(next: T, merge: string | null = null, same: (a: T, b: T) => boolean = Object.is): boolean {
    if (same(this.current, next)) return false;
    const at = this.now();
    const merges = merge !== null && merge === this.lastKey && at - this.lastAt <= this.mergeMs && this.past.length > 0;
    if (!merges) {
      this.past.push(this.current);
      if (this.past.length > this.limit) this.past.shift();
    }
    this.current = next;
    this.future = [];
    this.lastKey = merge;
    this.lastAt = at;
    return true;
  }

  undo(): T | null {
    const prev = this.past.pop();
    if (prev === undefined) return null;
    this.future.push(this.current);
    this.current = prev;
    this.lastKey = null;
    return prev;
  }

  redo(): T | null {
    const next = this.future.pop();
    if (next === undefined) return null;
    this.past.push(this.current);
    this.current = next;
    this.lastKey = null;
    return next;
  }

  /** Replaces the state without making a step, for example after reloading what is on disk. Clears history. */
  reset(value: T): void {
    this.past = [];
    this.future = [];
    this.current = value;
    this.lastKey = null;
  }

  /** Ends merging, so the next edit starts a new step even with the same key. */
  seal(): void {
    this.lastKey = null;
  }
}
