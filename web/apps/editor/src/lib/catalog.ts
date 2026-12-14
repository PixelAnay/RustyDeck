// Widget manifests the editor knows (BLUEPRINT.md 13.1). One entry per type in the panel's widget registry
// (web/apps/panel/src/widgets/registry.ts); `catalog.test.ts` keeps the two lists in step by name.
import { t, type MessageKey } from './i18n';
import type { Options } from './layout';
import { moreManifests } from './catalog-more';

export type Category = 'computer' | 'media' | 'time' | 'info' | 'control';
export const categories: readonly Category[] = ['computer', 'media', 'time', 'info', 'control'];
export const CATEGORY_KEY: Record<Category, MessageKey> = {
  computer: 'cat.computer',
  media: 'cat.media',
  time: 'cat.time',
  info: 'cat.info',
  control: 'cat.control'
};

export type NeedKind = 'setup' | 'permission' | 'internet';
export interface Need {
  kind: NeedKind;
  /** What exactly is needed, in the badge's tooltip and in the inspector. */
  text: MessageKey;
}

export type FieldType = 'text' | 'textarea' | 'number' | 'select' | 'segmented' | 'toggle';
export interface Choice {
  value: string;
  label: MessageKey;
}

export interface OptionSchema {
  key: string;
  type: FieldType;
  label: MessageKey;
  help?: MessageKey;
  level: 'basic' | 'advanced';
  /** Value used when the option is missing. `undefined` means the field starts empty. */
  default?: string | number | boolean;
  choices?: readonly Choice[];
  min?: number;
  max?: number;
  step?: number;
  unit?: string;
  placeholder?: MessageKey;
}

export interface Manifest {
  type: string;
  name: MessageKey;
  description: MessageKey;
  category: Category;
  keywords: readonly string[];
  size: { default: [number, number]; min: [number, number]; max: [number, number] };
  needs: readonly Need[];
  options: readonly OptionSchema[];
  /** Options set when the widget is placed from the catalog. */
  initial?: Options;
  /** A line under the form for options the editor cannot edit yet. */
  note?: MessageKey;
}

const LABEL: OptionSchema = { key: 'label', type: 'text', label: 'opt.label', help: 'opt.label.help', level: 'basic' };

export const METRIC_CHOICES: readonly Choice[] = [
  { value: 'sys.cpu.usage', label: 'metric.cpu.usage' },
  { value: 'sys.cpu.tempC', label: 'metric.cpu.temp' },
  { value: 'sys.mem.usage', label: 'metric.mem.usage' },
  { value: 'sys.net.rxBps', label: 'metric.net.rx' },
  { value: 'sys.net.txBps', label: 'metric.net.tx' }
];

const baseManifests: readonly Manifest[] = [
  {
    type: 'clock',
    name: 'widget.clock.name',
    description: 'widget.clock.desc',
    category: 'time',
    keywords: ['time', 'date', 'hour', 'uhr', 'horloge'],
    size: { default: [4, 2], min: [2, 1], max: [12, 6] },
    needs: [],
    options: [
      { key: 'seconds', type: 'toggle', label: 'widget.clock.opt.seconds', level: 'basic', default: false },
      { key: 'date', type: 'toggle', label: 'widget.clock.opt.date', level: 'basic', default: true }
    ]
  },
  {
    type: 'metric',
    name: 'widget.metric.name',
    description: 'widget.metric.desc',
    category: 'computer',
    keywords: ['cpu', 'ram', 'memory', 'temperature', 'network', 'gauge', 'chart', 'usage'],
    size: { default: [4, 3], min: [2, 1], max: [12, 6] },
    needs: [],
    initial: { metric: 'sys.cpu.usage', style: 'tile' },
    options: [
      { key: 'metric', type: 'select', label: 'widget.metric.opt.metric', level: 'basic', default: 'sys.cpu.usage', choices: METRIC_CHOICES },
      {
        key: 'style',
        type: 'segmented',
        label: 'widget.metric.opt.style',
        level: 'basic',
        default: 'tile',
        choices: [
          { value: 'tile', label: 'style.tile' },
          { value: 'gauge', label: 'style.gauge' },
          { value: 'chart', label: 'style.chart' }
        ]
      },
      { ...LABEL, level: 'advanced' },
      { key: 'warnAt', type: 'number', label: 'widget.metric.opt.warnAt', help: 'widget.metric.opt.warnAt.help', level: 'advanced', min: 0, step: 1 },
      { key: 'critAt', type: 'number', label: 'widget.metric.opt.critAt', level: 'advanced', min: 0, step: 1 },
      { key: 'max', type: 'number', label: 'widget.metric.opt.max', help: 'widget.metric.opt.max.help', level: 'advanced', min: 1, step: 1 }
    ]
  },
  {
    type: 'meters',
    name: 'widget.meters.name',
    description: 'widget.meters.desc',
    category: 'computer',
    keywords: ['cpu', 'memory', 'ram', 'bars', 'list'],
    size: { default: [4, 3], min: [3, 2], max: [12, 6] },
    needs: [],
    options: [{ ...LABEL, level: 'basic' }],
    note: 'widget.meters.note'
  },
  {
    type: 'net',
    name: 'widget.net.name',
    description: 'widget.net.desc',
    category: 'computer',
    keywords: ['network', 'download', 'upload', 'speed', 'wifi', 'ethernet'],
    size: { default: [4, 2], min: [3, 1], max: [12, 6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'now-playing',
    name: 'widget.nowPlaying.name',
    description: 'widget.nowPlaying.desc',
    category: 'media',
    keywords: ['music', 'song', 'track', 'spotify', 'player', 'media'],
    size: { default: [6, 3], min: [4, 2], max: [12, 6] },
    needs: [{ kind: 'permission', text: 'need.media' }],
    options: [LABEL]
  },
  {
    type: 'volume',
    name: 'widget.volume.name',
    description: 'widget.volume.desc',
    category: 'media',
    keywords: ['audio', 'sound', 'mute', 'speaker'],
    size: { default: [4, 2], min: [3, 1], max: [12, 6] },
    needs: [{ kind: 'permission', text: 'need.volume' }],
    options: [LABEL]
  },
  {
    type: 'action-grid',
    name: 'widget.actionGrid.name',
    description: 'widget.actionGrid.desc',
    category: 'control',
    keywords: ['shortcut', 'button', 'macro', 'hotkey', 'launch'],
    size: { default: [6, 3], min: [3, 2], max: [12, 6] },
    needs: [{ kind: 'setup', text: 'need.actions' }],
    options: [LABEL],
    note: 'widget.actionGrid.note'
  },
  {
    type: 'note',
    name: 'widget.note.name',
    description: 'widget.note.desc',
    category: 'info',
    keywords: ['text', 'memo', 'reminder'],
    size: { default: [4, 2], min: [2, 1], max: [12, 6] },
    needs: [{ kind: 'setup', text: 'need.text' }],
    options: [
      { key: 'text', type: 'textarea', label: 'widget.note.opt.text', level: 'basic', placeholder: 'widget.note.opt.text.placeholder' },
      { ...LABEL, level: 'advanced' }
    ]
  },
  {
    type: 'value',
    name: 'widget.value.name',
    description: 'widget.value.desc',
    category: 'info',
    keywords: ['push', 'webhook', 'number', 'status', 'key'],
    size: { default: [3, 2], min: [2, 1], max: [12, 6] },
    needs: [{ kind: 'setup', text: 'need.key' }],
    options: [
      { key: 'key', type: 'text', label: 'widget.value.opt.key', help: 'widget.value.opt.key.help', level: 'basic', placeholder: 'widget.value.opt.key.placeholder' },
      { key: 'unit', type: 'text', label: 'widget.value.opt.unit', level: 'basic' },
      { ...LABEL, level: 'advanced' }
    ]
  },
  {
    type: 'inbox',
    name: 'widget.inbox.name',
    description: 'widget.inbox.desc',
    category: 'info',
    keywords: ['notification', 'message', 'alert', 'toast'],
    size: { default: [4, 3], min: [3, 2], max: [12, 6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'title',
    name: 'widget.title.name',
    description: 'widget.title.desc',
    category: 'info',
    keywords: ['heading', 'header', 'text', 'label'],
    size: { default: [6, 1], min: [2, 1], max: [12, 2] },
    needs: [{ kind: 'setup', text: 'need.text' }],
    options: [
      { key: 'text', type: 'text', label: 'widget.title.opt.text', level: 'basic' },
      {
        key: 'align',
        type: 'segmented',
        label: 'widget.title.opt.align',
        level: 'basic',
        default: 'start',
        choices: [
          { value: 'start', label: 'align.start' },
          { value: 'center', label: 'align.center' }
        ]
      }
    ]
  },
  {
    type: 'weather',
    name: 'widget.weather.name',
    description: 'widget.weather.desc',
    category: 'info',
    keywords: ['forecast', 'temperature', 'rain', 'sun', 'outside'],
    size: { default: [4, 2], min: [3, 2], max: [12, 6] },
    needs: [{ kind: 'internet', text: 'need.internet' }],
    options: [
      {
        key: 'units',
        type: 'segmented',
        label: 'widget.weather.opt.units',
        level: 'basic',
        default: 'C',
        choices: [
          { value: 'C', label: 'units.c' },
          { value: 'F', label: 'units.f' }
        ]
      },
      { ...LABEL, level: 'advanced' }
    ]
  }
];

export const manifests: readonly Manifest[] = [...baseManifests, ...moreManifests];

const byType = new Map(manifests.map((m) => [m.type, m]));

export function manifestOf(type: string): Manifest | undefined {
  return byType.get(type);
}

/** Lower case, accents folded, so "Uhr" and "uhr" and "Café" and "cafe" match alike. */
export function fold(text: string): string {
  return text
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase();
}

/** Words that a search can match: name and description in the UI language, English name, type id and keywords. */
function haystack(m: Manifest, name: string, description: string): string {
  return fold([name, description, m.type, ...m.keywords, t(CATEGORY_KEY[m.category])].join(' '));
}

export interface Filter {
  query: string;
  category: Category | 'all';
}

/** Word-AND matching: every word of the query must appear somewhere in the widget's text. */
export function filterCatalog(list: readonly Manifest[], filter: Filter, translate: (k: MessageKey) => string = t): Manifest[] {
  const words = fold(filter.query).split(/\s+/).filter(Boolean);
  return list.filter((m) => {
    if (filter.category !== 'all' && m.category !== filter.category) return false;
    if (words.length === 0) return true;
    const text = haystack(m, translate(m.name), translate(m.description));
    return words.every((w) => text.includes(w));
  });
}

/** Options for a freshly placed widget: manifest defaults for basic fields that have one, plus `initial`. */
export function initialOptions(m: Manifest): Options {
  return { ...(m.initial ?? {}) };
}

/** Needs that still hold for these options, so a filled-in note no longer shows "needs setup". */
export function pendingNeeds(m: Manifest, options: Options): Need[] {
  return m.needs.filter((n) => {
    if (n.kind !== 'setup') return true;
    if (m.type === 'note' || m.type === 'title') return !(typeof options.text === 'string' && options.text.trim() !== '');
    if (m.type === 'value') return !(typeof options.key === 'string' && options.key.trim() !== '');
    if (m.type === 'action-grid') return !(Array.isArray(options.actions) && options.actions.length > 0);
    return true;
  });
}
