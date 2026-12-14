// Generated option forms: manifest schema in, form model out, and edits coerced back into widget options.
import { t, type MessageKey } from './i18n';
import { manifestOf, type Manifest, type OptionSchema } from './catalog';
import type { Options } from './layout';

export type FieldValue = string | number | boolean;

export interface FieldModel {
  schema: OptionSchema;
  /** What the control shows. Text and number fields show '' when unset. */
  value: FieldValue;
  /** True when the options hold a value for this key, so the form can offer "Reset". */
  set: boolean;
  choices: Array<{ value: string; label: string }>;
}

export interface FormModel {
  basic: FieldModel[];
  advanced: FieldModel[];
}

/** Early layouts wrote `topic` and `field` instead of `metric`; the form reads both. */
function effective(options: Options, key: string): unknown {
  if (key === 'metric' && typeof options.metric !== 'string' && typeof options.topic === 'string' && options.topic !== '') {
    return `${options.topic}.${typeof options.field === 'string' && options.field !== '' ? options.field : 'usage'}`;
  }
  return options[key];
}

export function fieldModel(schema: OptionSchema, options: Options): FieldModel {
  const raw = effective(options, schema.key);
  const set = raw !== undefined && raw !== null && raw !== '';
  const fallback = schema.default ?? (schema.type === 'toggle' ? false : '');
  let value: FieldValue = fallback;
  if (set && (typeof raw === 'string' || typeof raw === 'number' || typeof raw === 'boolean')) value = raw;
  const choices = (schema.choices ?? []).map((c) => ({ value: c.value, label: t(c.label) }));
  // A value written by hand or by an older editor stays visible instead of silently snapping to the first choice.
  if ((schema.type === 'select' || schema.type === 'segmented') && typeof value === 'string' && value !== '' && !choices.some((c) => c.value === value)) {
    choices.push({ value, label: value });
  }
  return { schema, value, set, choices };
}

export function formModel(m: Manifest, options: Options): FormModel {
  const fields = m.options.map((s) => fieldModel(s, options));
  return { basic: fields.filter((f) => f.schema.level === 'basic'), advanced: fields.filter((f) => f.schema.level === 'advanced') };
}

export function formFor(type: string, options: Options): FormModel | null {
  const m = manifestOf(type);
  return m ? formModel(m, options) : null;
}

export type Applied = { ok: true; options: Options } | { ok: false; error: MessageKey };

/**
 * Writes one field's input into the options. Empty text or number removes the key (no empty strings in the file).
 * Invalid input is refused with a message and the options stay as they were.
 */
export function applyField(options: Options, schema: OptionSchema, input: string | boolean): Applied {
  const next: Options = { ...options };
  const clear = (): Applied => {
    delete next[schema.key];
    return { ok: true, options: next };
  };
  switch (schema.type) {
    case 'toggle':
      next[schema.key] = input === true;
      return { ok: true, options: next };
    case 'number': {
      const text = String(input).trim();
      if (text === '') return clear();
      const n = Number(text);
      if (!Number.isFinite(n)) return { ok: false, error: 'opt.error.number' };
      if (schema.min !== undefined && n < schema.min) return { ok: false, error: 'opt.error.min' };
      if (schema.max !== undefined && n > schema.max) return { ok: false, error: 'opt.error.max' };
      next[schema.key] = n;
      return { ok: true, options: next };
    }
    case 'select':
    case 'segmented': {
      const v = String(input);
      if (v === '') return clear();
      next[schema.key] = v;
      // `metric` replaces the early topic and field pair, so the old pair must not override it.
      if (schema.key === 'metric') {
        delete next.topic;
        delete next.field;
      }
      return { ok: true, options: next };
    }
    default: {
      const v = String(input);
      if (v.trim() === '') return clear();
      next[schema.key] = v;
      return { ok: true, options: next };
    }
  }
}

export function resetField(options: Options, schema: OptionSchema): Options {
  const next = { ...options };
  delete next[schema.key];
  return next;
}
