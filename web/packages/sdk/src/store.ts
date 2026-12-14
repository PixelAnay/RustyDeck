// Minimal store implementing the Svelte store contract, so widgets can use `$store` without the SDK importing Svelte.
export interface Readable<T> {
  subscribe(run: (value: T) => void): () => void;
}

export interface Writable<T> extends Readable<T> {
  set(value: T): void;
  update(fn: (value: T) => T): void;
  /** Current value without subscribing. */
  get(): T;
}

type Start<T> = (set: (value: T) => void) => (() => void) | void;

/**
 * A writable store. `start` runs when the first subscriber arrives and its return value runs when the last one leaves,
 * which is how topic stores retain and release a subscription on demand.
 */
export function writable<T>(initial: T, start?: Start<T>): Writable<T> {
  let value = initial;
  const subs = new Set<(v: T) => void>();
  let stop: (() => void) | void;

  const set = (next: T): void => {
    if (Object.is(next, value) && (next === null || typeof next !== 'object')) return;
    value = next;
    for (const run of [...subs]) run(value);
  };

  return {
    set,
    update: (fn) => set(fn(value)),
    get: () => value,
    subscribe(run) {
      subs.add(run);
      if (subs.size === 1 && start) stop = start(set);
      run(value);
      return () => {
        subs.delete(run);
        if (subs.size === 0 && stop) {
          stop();
          stop = undefined;
        }
      };
    }
  };
}

export function readable<T>(initial: T, start?: Start<T>): Readable<T> {
  const { subscribe } = writable(initial, start);
  return { subscribe };
}

/** Reads the current value of any store once. */
export function get<T>(store: Readable<T>): T {
  let v!: T;
  store.subscribe((x) => (v = x))();
  return v;
}

/** Combines a list of stores into one store of their values, in order. An empty list gives an empty array. */
export function derivedList<T>(stores: ReadonlyArray<Readable<T>>): Readable<T[]> {
  return readable<T[]>([], (set) => {
    const values: T[] = new Array<T>(stores.length);
    const ready = new Array<boolean>(stores.length).fill(false);
    let primed = false;
    const emit = (): void => {
      if (primed) set(values.slice());
    };
    const offs = stores.map((s, i) =>
      s.subscribe((v) => {
        values[i] = v;
        ready[i] = true;
        emit();
      })
    );
    primed = ready.every(Boolean);
    set(values.slice());
    return () => offs.forEach((off) => off());
  });
}
