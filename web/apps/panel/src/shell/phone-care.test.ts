import { afterEach, describe, expect, it, vi } from 'vitest';
import { writable, type TopicState } from '@rustydeck/sdk';
import { startPhoneCare } from './phone-care';

afterEach(() => {
  vi.useRealTimers();
});

function live(value: unknown): TopicState<unknown> {
  return { status: 'live', value, updatedAt: 1, reason: null };
}

function setup(initial: TopicState<unknown>) {
  const topic = writable<TopicState<unknown>>(initial);
  const asked: string[] = [];
  const session = {
    topic: (id: string) => {
      asked.push(id);
      return { subscribe: topic.subscribe };
    }
  };
  const bridge = {
    setCareSettings: vi.fn((_: string) => true),
    setStartOnBoot: vi.fn(),
    setHomeApp: vi.fn(),
    setPinned: vi.fn(),
    careState: vi.fn(() => JSON.stringify({ mode: 'active', black: false, clock: false }))
  };
  return { topic, session: session as never, bridge, asked };
}

describe('startPhoneCare', () => {
  it('does nothing without a bridge (browser panel)', () => {
    const { session, asked } = setup(live({ dimLevel: 20 }));
    const stop = startPhoneCare(session, null);
    expect(asked).toEqual([]);
    stop();
  });

  it('applies the care settings once after the debounce and the kiosk flags only when they changed', () => {
    vi.useFakeTimers();
    const { topic, session, bridge } = setup(live({ idleDimSec: 300, dimLevel: 20, pinned: true, homeApp: false }));
    const stop = startPhoneCare(session, bridge, { debounceMs: 100 });
    expect(bridge.setCareSettings).not.toHaveBeenCalled();
    vi.advanceTimersByTime(100);
    expect(bridge.setCareSettings).toHaveBeenCalledTimes(1);
    expect(JSON.parse(bridge.setCareSettings.mock.calls[0]![0])).toEqual({ idleDimSec: 300, dimLevel: 20 });
    expect(bridge.setPinned).toHaveBeenCalledWith(true);
    expect(bridge.setHomeApp).toHaveBeenCalledWith(false);
    expect(bridge.setStartOnBoot).not.toHaveBeenCalled();

    // The same value again changes nothing.
    topic.set(live({ idleDimSec: 300, dimLevel: 20, pinned: true, homeApp: false }));
    vi.advanceTimersByTime(500);
    expect(bridge.setCareSettings).toHaveBeenCalledTimes(1);
    expect(bridge.setPinned).toHaveBeenCalledTimes(1);

    // One changed key sends only that key; a changed kiosk flag calls only its method.
    topic.set(live({ idleDimSec: 300, dimLevel: 35, pinned: true, homeApp: true, startOnBoot: true }));
    vi.advanceTimersByTime(100);
    expect(bridge.setCareSettings).toHaveBeenCalledTimes(2);
    expect(JSON.parse(bridge.setCareSettings.mock.calls[1]![0])).toEqual({ dimLevel: 35 });
    expect(bridge.setPinned).toHaveBeenCalledTimes(1);
    expect(bridge.setHomeApp).toHaveBeenLastCalledWith(true);
    expect(bridge.setStartOnBoot).toHaveBeenCalledWith(true);
    stop();
  });

  it('merges a burst of changes into one call', () => {
    vi.useFakeTimers();
    const { topic, session, bridge } = setup(live({ dimLevel: 20 }));
    startPhoneCare(session, bridge, { debounceMs: 100 });
    vi.advanceTimersByTime(50);
    topic.set(live({ dimLevel: 25 }));
    vi.advanceTimersByTime(50);
    topic.set(live({ dimLevel: 30 }));
    vi.advanceTimersByTime(100);
    expect(bridge.setCareSettings).toHaveBeenCalledTimes(1);
    expect(JSON.parse(bridge.setCareSettings.mock.calls[0]![0])).toEqual({ dimLevel: 30 });
  });

  it('tolerates a missing topic, an empty object and bad values', () => {
    vi.useFakeTimers();
    const { topic, session, bridge } = setup({ status: 'unavailable', value: null, updatedAt: null, reason: 'unknown topic' });
    startPhoneCare(session, bridge, { debounceMs: 10 });
    topic.set({ status: 'loading', value: null, updatedAt: null, reason: null });
    topic.set(live(null));
    topic.set(live([1]));
    topic.set(live({}));
    vi.advanceTimersByTime(100);
    expect(bridge.setCareSettings).not.toHaveBeenCalled();
    expect(bridge.setPinned).not.toHaveBeenCalled();
  });

  it('tells the page care changed so it can re-read lockNight, and survives a bridge that throws', () => {
    vi.useFakeTimers();
    const onCare = vi.fn();
    (window as unknown as { rustydeck: unknown }).rustydeck = { onCare };
    const { session, bridge } = setup(live({ lockNight: true }));
    startPhoneCare(session, bridge, { debounceMs: 10 });
    vi.advanceTimersByTime(10);
    expect(onCare).toHaveBeenCalledTimes(1);
    delete (window as unknown as { rustydeck?: unknown }).rustydeck;

    const bad = setup(live({ dimLevel: 20, pinned: true }));
    bad.bridge.setPinned.mockImplementation(() => {
      throw new Error('gone');
    });
    startPhoneCare(bad.session, bad.bridge, { debounceMs: 10 });
    expect(() => vi.advanceTimersByTime(10)).not.toThrow();
    expect(bad.bridge.setCareSettings).toHaveBeenCalledTimes(1);
  });

  it('stop cancels a pending apply', () => {
    vi.useFakeTimers();
    const { session, bridge } = setup(live({ dimLevel: 20 }));
    const stop = startPhoneCare(session, bridge, { debounceMs: 100 });
    stop();
    vi.advanceTimersByTime(500);
    expect(bridge.setCareSettings).not.toHaveBeenCalled();
  });
});
