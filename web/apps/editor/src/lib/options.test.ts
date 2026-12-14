import { describe, expect, it } from 'vitest';
import { manifestOf, type OptionSchema } from './catalog';
import { applyField, fieldModel, formFor, resetField } from './options';

const schema = (type: string, key: string): OptionSchema => {
  const found = manifestOf(type)?.options.find((o) => o.key === key);
  if (!found) throw new Error(`no ${type}.${key}`);
  return found;
};

describe('form model', () => {
  it('splits basic and advanced fields in manifest order', () => {
    const form = formFor('metric', {});
    expect(form?.basic.map((f) => f.schema.key)).toEqual(['metric', 'style']);
    expect(form?.advanced.map((f) => f.schema.key)).toEqual(['label', 'warnAt', 'critAt', 'max']);
  });

  it('shows defaults for missing options and marks only explicit ones as set', () => {
    const form = formFor('metric', { style: 'gauge' });
    const style = form?.basic.find((f) => f.schema.key === 'style');
    const metric = form?.basic.find((f) => f.schema.key === 'metric');
    expect(style).toMatchObject({ value: 'gauge', set: true });
    expect(metric).toMatchObject({ value: 'sys.cpu.usage', set: false });
    expect(form?.advanced.find((f) => f.schema.key === 'warnAt')).toMatchObject({ value: '', set: false });
  });

  it('reads the early topic and field pair as a metric choice', () => {
    expect(fieldModel(schema('metric', 'metric'), { topic: 'sys.mem', field: 'usage' }).value).toBe('sys.mem.usage');
  });

  it('keeps an unknown stored choice visible', () => {
    const f = fieldModel(schema('metric', 'metric'), { metric: 'sys.gpu.usage' });
    expect(f.value).toBe('sys.gpu.usage');
    expect(f.choices.map((c) => c.value)).toContain('sys.gpu.usage');
  });

  it('gives toggles their default', () => {
    expect(fieldModel(schema('clock', 'date'), {}).value).toBe(true);
    expect(fieldModel(schema('clock', 'seconds'), {}).value).toBe(false);
  });

  it('returns null for a type the editor does not know', () => {
    expect(formFor('mystery', {})).toBeNull();
  });
});

describe('applyField', () => {
  it('stores numbers as numbers and removes the key when emptied', () => {
    const warn = schema('metric', 'warnAt');
    const set = applyField({}, warn, '80');
    expect(set).toEqual({ ok: true, options: { warnAt: 80 } });
    expect(applyField({ warnAt: 80, style: 'tile' }, warn, '')).toEqual({ ok: true, options: { style: 'tile' } });
  });

  it('refuses bad numbers and keeps the options', () => {
    const warn = schema('metric', 'warnAt');
    expect(applyField({}, warn, 'abc')).toEqual({ ok: false, error: 'opt.error.number' });
    expect(applyField({}, warn, '-3')).toEqual({ ok: false, error: 'opt.error.min' });
  });

  it('writes toggles as booleans, including false', () => {
    expect(applyField({}, schema('clock', 'seconds'), true)).toEqual({ ok: true, options: { seconds: true } });
    expect(applyField({ seconds: true }, schema('clock', 'seconds'), false)).toEqual({ ok: true, options: { seconds: false } });
  });

  it('writes no empty strings and leaves other options alone', () => {
    const text = schema('note', 'text');
    expect(applyField({ label: 'x' }, text, 'Hello')).toEqual({ ok: true, options: { label: 'x', text: 'Hello' } });
    expect(applyField({ text: 'Hello', label: 'x' }, text, '   ')).toEqual({ ok: true, options: { label: 'x' } });
  });

  it('replaces the early topic and field pair when a metric is chosen', () => {
    const out = applyField({ topic: 'sys.cpu', field: 'usage', style: 'tile' }, schema('metric', 'metric'), 'sys.mem.usage');
    expect(out).toEqual({ ok: true, options: { metric: 'sys.mem.usage', style: 'tile' } });
  });

  it('resets one field only', () => {
    expect(resetField({ style: 'gauge', warnAt: 5 }, schema('metric', 'style'))).toEqual({ warnAt: 5 });
  });
});
