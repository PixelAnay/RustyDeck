import { describe, expect, it } from 'vitest';
import { formatRate, sparkPath, topicsOf } from './widgets';

describe('widgets helpers', () => {
  it('formats rates', () => {
    expect(formatRate(512)).toBe('512 B/s');
    expect(formatRate(1500000)).toBe('1.5 MB/s');
  });
  it('builds a spark path and skips short series', () => {
    expect(sparkPath([1])).toBe('');
    expect(sparkPath([0, 100], 100)).toBe('M0.0 100.0L100.0 0.0');
  });
  it('collects topics', () => {
    expect(topicsOf([{ id: 'a', type: 'metric', topic: 'sys.cpu', x: 0, y: 0, w: 1, h: 1 }, { id: 'b', type: 'clock', x: 0, y: 0, w: 1, h: 1 }])).toEqual(['sys.cpu']);
  });
});
