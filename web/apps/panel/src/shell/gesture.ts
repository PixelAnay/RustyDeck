// Swipe decision and idle-return timer. Pure logic so it can be tested without a DOM.

/**
 * -1 = go to the next page (finger moved left), 1 = previous page, 0 = settle back.
 * A drag of more than 20 % of the width or 40 px commits. A quick flick (over 0.4 px/ms and at least 24 px) commits too.
 */
export function decideSwipe(dx: number, elapsedMs: number, width: number): -1 | 0 | 1 {
  const dist = Math.abs(dx);
  const speed = dist / Math.max(1, elapsedMs);
  const commits = dist >= Math.max(40, width * 0.2) || (speed > 0.4 && dist >= 24);
  if (!commits) return 0;
  return dx < 0 ? -1 : 1;
}

/** At the first or last page a drag is damped so the edge feels like an edge. */
export function dampAtEdge(dx: number, index: number, count: number): number {
  const pushingPastStart = index === 0 && dx > 0;
  const pushingPastEnd = index === count - 1 && dx < 0;
  return pushingPastStart || pushingPastEnd ? dx / 4 : dx;
}

export interface IdleReturn {
  /** Call on every touch or key press. */
  poke(): void;
  stop(): void;
}

/**
 * Calls `goHome` after `timeoutSec` without a poke, unless the panel is already home or the timeout is 0.
 * One timer, restarted on activity. `timeoutSec` is read on every poke, so a per-page override takes effect on the next touch.
 */
export function createIdleReturn(opts: { timeoutSec: () => number; isHome: () => boolean; goHome: () => void }): IdleReturn {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const arm = (): void => {
    clearTimeout(timer);
    timer = undefined;
    const sec = opts.timeoutSec();
    if (sec <= 0 || opts.isHome()) return;
    timer = setTimeout(() => {
      timer = undefined;
      if (!opts.isHome()) opts.goHome();
    }, sec * 1000);
  };
  return { poke: arm, stop: () => clearTimeout(timer) };
}