// Live events of the agent for the shell: toasts, page switches, refresh, night mode and the PC lock state.
// They ride on normal topics (docs/topics-m7.md), so USB and Wi-Fi sessions get them the same way and a reconnect replays nothing.
import type { EventsTopic } from '@rustydeck/sdk';
import type { Session } from '../store/session';
import { lockedOf, type Phone } from './phone';
import { createSeqGate, toNotice, type Notice } from './notify';
import { playTone } from './sound';

export interface LiveHooks {
  toast(n: Notice): void;
  /** `page` is an id, `next`, `prev` or `back`. `countdown` is seconds, 0 for at once. */
  page(page: string, countdown: number): void;
  refresh(): void;
}

export function startLive(session: Session, phone: Phone, hooks: LiveHooks, untitled: string, play: (name: string | null) => void = playTone): { stop(): void; refreshLock(): void } {
  const notifyGate = createSeqGate();
  const eventGate = createSeqGate();
  let lastLocked: boolean | null = null;

  // Only a real value counts. The loading state has no items and would make the baseline 0 and replay the whole ring.
  const hasValue = (s: { status: string }): boolean => s.status === 'live' || s.status === 'stale';

  const offNotify = session.topic<EventsTopic>('notify').subscribe((s) => {
    if (!hasValue(s)) return;
    for (const item of notifyGate.fresh(s.value)) {
      if (item.kind !== 'notify') continue;
      const n = toNotice(item.data, untitled);
      if (!n) continue;
      if (n.wake) phone.wake();
      if (n.vibrate) phone.vibrate(n.vibrate);
      play(n.sound);
      hooks.toast(n);
    }
  });

  const offEvents = session.topic<EventsTopic>('events').subscribe((s) => {
    if (!hasValue(s)) return;
    for (const item of eventGate.fresh(s.value)) {
      const d = item.data as Record<string, unknown> | null;
      if (item.kind === 'page' && d && typeof d.page === 'string') {
        hooks.page(d.page, typeof d.countdown === 'number' ? Math.max(0, Math.min(60, d.countdown)) : 0);
      } else if (item.kind === 'refresh') hooks.refresh();
      else if (item.kind === 'night' && d && typeof d.on === 'boolean') phone.setNight(d.on);
    }
  });

  // Phone care can switch to night while the PC is locked (care setting lockNight). The topic is watched only while that setting is
  // on, so a panel that does not use it asks the PC for nothing. `refreshLock` re-reads the setting (call it when care changes).
  let offLock: (() => void) | null = null;
  const refreshLock = (): void => {
    const want = phone.lockNight();
    if (want && !offLock) {
      offLock = session.topic<unknown>('pc.locked').subscribe((s) => {
        const locked = hasValue(s) ? lockedOf(s.value) : null;
        if (locked === null || locked === lastLocked) return;
        lastLocked = locked;
        phone.setPcLocked(locked);
      });
    } else if (!want && offLock) {
      offLock();
      offLock = null;
      lastLocked = null;
    }
  };
  refreshLock();

  return {
    refreshLock,
    stop: () => {
      offNotify();
      offEvents();
      offLock?.();
      offLock = null;
    }
  };
}
