// Countdown that survives timer drift: it stores the end time and recomputes the remaining time on every tick.
// The tick timer exists only while running.
export function createCountdown(onDone: () => void, now: () => number = () => Date.now()) {
  let ms = $state(0);
  let running = $state(false);
  let endAt = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function tick(): void {
    ms = Math.max(0, endAt - now());
    if (ms <= 0) {
      running = false;
      onDone();
      return;
    }
    timer = setTimeout(tick, (ms % 1000) + 5);
  }

  return {
    get ms() {
      return ms;
    },
    get running() {
      return running;
    },
    set(totalMs: number): void {
      clearTimeout(timer);
      running = false;
      ms = totalMs;
    },
    start(): void {
      if (running || ms <= 0) return;
      endAt = now() + ms;
      running = true;
      clearTimeout(timer);
      timer = setTimeout(tick, (ms % 1000) + 5);
    },
    pause(): void {
      if (!running) return;
      clearTimeout(timer);
      ms = Math.max(0, endAt - now());
      running = false;
    },
    destroy(): void {
      clearTimeout(timer);
    }
  };
}

/** 83000 gives "1:23", 3_700_000 gives "1:01:40". */
export function clock(ms: number): string {
  const s = Math.ceil(ms / 1000);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const p = (n: number): string => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${p(m)}:${p(s % 60)}` : `${m}:${p(s % 60)}`;
}

export function minutesList(v: unknown, fallback: number[]): number[] {
  const parts = typeof v === 'string' ? v.split(/[\s,]+/) : [];
  const out = parts.map(Number).filter((n) => Number.isFinite(n) && n > 0 && n <= 1440);
  return out.length > 0 ? out.slice(0, 6) : fallback;
}

