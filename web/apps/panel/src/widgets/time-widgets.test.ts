// Tests of the widgets that need no topic: checklist, pomodoro, timer, analog clock, world clock, month, and the countdown helper.
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { preloadWidgets } from './harness';
import { cfg, cleanAll, flushSync, show } from './ext-test-kit';
import { clock, createCountdown, minutesList } from './countdown.svelte';

beforeAll(preloadWidgets, 60_000);
afterEach(() => {
  cleanAll();
  vi.useRealTimers();
});

describe('countdown helper', () => {
  it('formats minutes and hours', () => {
    expect(clock(83_000)).toBe('1:23');
    expect(clock(3_700_000)).toBe('1:01:40');
    expect(clock(0)).toBe('0:00');
    expect(clock(500)).toBe('0:01');
  });

  it('reads a preset list and falls back on nonsense', () => {
    expect(minutesList('1, 5 10', [3])).toEqual([1, 5, 10]);
    expect(minutesList('x, -1, 0, 5000', [3])).toEqual([3]);
    expect(minutesList('1,2,3,4,5,6,7,8', [3])).toHaveLength(6);
    expect(minutesList(undefined, [2])).toEqual([2]);
  });

  it('counts down from the stored end time and calls back once', () => {
    vi.useFakeTimers();
    let t = 1000;
    const done = vi.fn();
    const cd = createCountdown(done, () => t);
    cd.set(3000);
    cd.start();
    expect(cd.running).toBe(true);
    t = 2000;
    vi.advanceTimersByTime(1100);
    expect(cd.ms).toBeLessThanOrEqual(2000);
    t = 4000;
    vi.advanceTimersByTime(1100);
    expect(done).toHaveBeenCalledTimes(1);
    expect(cd.running).toBe(false);
    expect(cd.ms).toBe(0);
    cd.destroy();
  });

  it('keeps the remaining time on pause', () => {
    vi.useFakeTimers();
    let t = 0;
    const cd = createCountdown(() => undefined, () => t);
    cd.set(60_000);
    cd.start();
    t = 20_000;
    cd.pause();
    expect(cd.running).toBe(false);
    expect(cd.ms).toBe(40_000);
    cd.destroy();
  });
});

describe('checklist', () => {
  beforeEach(() => localStorage.clear());

  it('needs items first', async () => {
    const w = await show(cfg('checklist'));
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain('Add at least one item, one per line.');
  });

  it('ticks items, counts them and remembers the ticks on this device', async () => {
    const options = { items: 'Milk\nBread\n\nEggs', label: 'Shopping' };
    const w = await show(cfg('checklist', options));
    expect(w.text()).toContain('Shopping (0/3)');
    const boxes = () => w.all('[role="checkbox"]');
    expect(boxes().map((b) => b.textContent?.trim())).toEqual(['Milk', 'Bread', 'Eggs']);
    boxes()[1]!.click();
    flushSync();
    expect(boxes()[1]!.getAttribute('aria-checked')).toBe('true');
    expect(w.text()).toContain('Shopping (1/3)');
    w.destroy();
    const again = await show(cfg('checklist', options));
    expect(again.all('[role="checkbox"]')[1]!.getAttribute('aria-checked')).toBe('true');
    again.all('[role="checkbox"]')[1]!.click();
    flushSync();
    expect(again.text()).toContain('Shopping (0/3)');
  });

  it('shows list items as text and counts what does not fit', async () => {
    const items = ['<b>bold</b>', ...Array.from({ length: 12 }, (_, i) => `Item ${i}`)].join('\n');
    const w = await show(cfg('checklist', { items }, { x: 0, y: 0, w: 4, h: 3 }));
    expect(w.target.querySelector('b')).toBeNull();
    expect(w.text()).toContain('<b>bold</b>');
    expect(w.text()).toMatch(/\d+ more items/);
  });
});

describe('timer', () => {
  it('starts, pauses, resets and shows a preset', async () => {
    const w = await show(cfg('timer', { presets: '2, 5' }));
    const label = () => w.q('[role="timer"]')!.textContent;
    expect(label()).toBe('2:00');
    const five = w.all('button').find((b) => b.textContent === '5 min')!;
    five.click();
    flushSync();
    expect(label()).toBe('5:00');
    const start = w.all('button').find((b) => b.textContent === 'Start')!;
    start.click();
    flushSync();
    expect(w.all('button').some((b) => b.textContent === 'Pause')).toBe(true);
    expect(w.all<HTMLButtonElement>('button').filter((b) => b.textContent === '2 min')[0]!.disabled).toBe(true);
    w.all('button').find((b) => b.textContent === 'Pause')!.click();
    flushSync();
    expect(w.all('button').some((b) => b.textContent === 'Start')).toBe(true);
    w.all('button').find((b) => b.textContent === 'Reset')!.click();
    flushSync();
    expect(label()).toBe('5:00');
  });

  it('says done, asks for attention and buzzes when the time is up', async () => {
    const w = await show(cfg('timer', { presets: '1' }));
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    w.all('button').find((b) => b.textContent === 'Start')!.click();
    flushSync();
    vi.advanceTimersByTime(61_000);
    flushSync();
    expect(w.q('[role="timer"]')!.textContent).toBe('Done');
    expect(w.deps.attention).toHaveBeenCalledWith('timer-1', true);
    w.all('button').find((b) => b.textContent === 'Reset')!.click();
    flushSync();
    expect(w.q('[role="timer"]')!.textContent).toBe('1:00');
    expect(w.deps.attention).toHaveBeenLastCalledWith('timer-1', false);
  });
});

describe('pomodoro', () => {
  it('runs focus, waits for you, then runs the break', async () => {
    const w = await show(cfg('pomodoro', { workMin: 1, breakMin: 2 }));
    expect(w.text()).toContain('Focus');
    expect(w.q('[role="timer"]')!.textContent).toBe('1:00');
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] });
    w.all('button').find((b) => b.textContent === 'Start')!.click();
    flushSync();
    vi.advanceTimersByTime(61_000);
    flushSync();
    expect(w.q('[role="timer"]')!.textContent).toBe('Time is up');
    expect(w.deps.attention).toHaveBeenCalledWith('pomodoro-1', true);
    w.all('button').find((b) => b.textContent === 'Start break')!.click();
    flushSync();
    expect(w.text()).toContain('Break');
    expect(w.text()).toContain('1 round done');
    expect(w.q('[role="timer"]')!.textContent).toMatch(/^(2:00|1:59)$/);
  });

  it('resets to focus and zero rounds', async () => {
    const w = await show(cfg('pomodoro', { workMin: 3 }));
    w.all('button').find((b) => b.textContent === 'Reset')!.click();
    flushSync();
    expect(w.q('[role="timer"]')!.textContent).toBe('3:00');
    expect(w.text()).toContain('0 rounds done');
  });
});

describe('analog clock', () => {
  it('turns the hands to the local time and names it for screen readers', async () => {
    vi.setSystemTime(new Date(2024, 0, 15, 3, 30, 15));
    const w = await show(cfg('analog-clock', { seconds: true }, { x: 0, y: 0, w: 3, h: 3 }));
    const svg = w.q('svg')!;
    expect(svg.getAttribute('role')).toBe('img');
    expect(svg.getAttribute('aria-label')).toMatch(/3:30:15/);
    const hands = w.all('line[transform]').map((l) => l.getAttribute('transform'));
    expect(hands).toContain('rotate(105)');
    expect(hands).toContain('rotate(90)');
    expect(hands).toContain('rotate(180)');
  });

  it('draws no second hand unless asked', async () => {
    vi.setSystemTime(new Date(2024, 0, 15, 3, 30, 15));
    const w = await show(cfg('analog-clock', {}, { x: 0, y: 0, w: 3, h: 3 }));
    expect(w.all('line[stroke="var(--accent)"]')).toHaveLength(0);
  });
});

describe('world clock', () => {
  it('shows each zone with its own local time and day', async () => {
    vi.setSystemTime(new Date(Date.UTC(2024, 0, 15, 12, 0)));
    const w = await show(cfg('world-clock', { zones: 'Berlin=Europe/Berlin\nAsia/Tokyo', hour12: false }));
    const rows = w.all('li').map((l) => l.textContent ?? '');
    expect(rows[0]).toContain('Berlin');
    expect(rows[0]).toMatch(/13:00/);
    expect(rows[1]).toContain('Tokyo');
    expect(rows[1]).toMatch(/21:00/);
    expect(rows[1]).toContain('Mon');
  });

  it('says a zone is unknown instead of showing a wrong time, and needs setup without zones', async () => {
    const w = await show(cfg('world-clock', { zones: 'Mars=Mars/Olympus' }));
    expect(w.text()).toContain('Unknown time zone');
    const none = await show(cfg('world-clock'));
    expect(none.state()).toBe('needs-setup');
  });
});

describe('month', () => {
  it('shows the month with today marked, weeks starting on Monday', async () => {
    vi.setSystemTime(new Date(2024, 1, 15, 12));
    const w = await show(cfg('month', {}, { x: 0, y: 0, w: 4, h: 4 }));
    expect(w.text()).toContain('February 2024');
    expect(w.all('[role="columnheader"]')).toHaveLength(7);
    const cells = w.all('[role="gridcell"]');
    expect(cells.length % 7).toBe(0);
    // 1 February 2024 was a Thursday: three empty cells before it when the week starts on Monday.
    expect(cells.slice(0, 4).map((c) => c.textContent)).toEqual(['', '', '', '1']);
    expect(cells.filter((c) => c.textContent !== '')).toHaveLength(29);
    expect(w.all('[data-today="true"]').map((c) => c.textContent)).toEqual(['15']);
  });

  it('starts on Sunday on request', async () => {
    vi.setSystemTime(new Date(2024, 1, 15, 12));
    const w = await show(cfg('month', { weekStart: 'sun' }, { x: 0, y: 0, w: 4, h: 4 }));
    const cells = w.all('[role="gridcell"]');
    expect(cells.slice(0, 5).map((c) => c.textContent)).toEqual(['', '', '', '', '1']);
  });
});


