// Pure parts of the Widgets screen: grouping, the selection kept in the URL hash, the one-widget preview layout
// and the read-only option rows. Nothing here touches the DOM or the agent.
import { CATEGORY_KEY, categories, initialOptions, manifestOf, type Category, type Manifest, type NeedKind, type OptionSchema } from '../catalog';
import { t, type MessageKey } from '../i18n';
import { serializeLayout, type EDoc } from '../layout';

export interface Group {
  category: Category;
  label: MessageKey;
  items: Manifest[];
}

/** Keeps the catalog order inside each category and the fixed category order between them. Empty groups are dropped. */
export function groupByCategory(list: readonly Manifest[]): Group[] {
  return categories
    .map((c) => ({ category: c, label: CATEGORY_KEY[c], items: list.filter((m) => m.category === c) }))
    .filter((g) => g.items.length > 0);
}

/** The widget type named in `#/widgets?w=clock`, or null. Unknown types are ignored so a stale link shows the empty pane. */
export function selectedFromHash(hash: string): string | null {
  const raw = hash.startsWith('#') ? hash.slice(1) : hash;
  const q = raw.split('?')[1];
  if (q === undefined) return null;
  const value = new URLSearchParams(q).get('w');
  return value !== null && manifestOf(value) ? value : null;
}

export function hashFor(type: string | null): string {
  return type === null ? '#/widgets' : `#/widgets?w=${encodeURIComponent(type)}`;
}

/** A layout with one page and one widget at its default size, on a grid exactly that big, so the panel fills the frame. */
export function previewLayoutFor(m: Manifest): Record<string, unknown> {
  const [w, h] = m.size.default;
  const doc: EDoc = {
    grid: { cols: w, rows: h },
    pages: [
      {
        id: 'widget-preview',
        title: t(m.name),
        hidden: false,
        extra: {},
        widgets: [{ id: 'preview-1', type: m.type, at: { x: 0, y: 0, w, h }, show: 'both', options: initialOptions(m) }]
      }
    ],
    extra: {}
  };
  return serializeLayout(doc);
}

export interface OptionRow {
  key: string;
  label: string;
  help: string | null;
  advanced: boolean;
  /** The default as the user would read it. `null` means the field starts empty. */
  value: string | null;
  choices: string[];
}

function shown(s: OptionSchema): string | null {
  if (s.default === undefined) return s.type === 'toggle' ? t('wd.opt.off') : null;
  if (typeof s.default === 'boolean') return s.default ? t('wd.opt.on') : t('wd.opt.off');
  const own = s.choices?.find((c) => c.value === String(s.default));
  const text = own ? t(own.label) : String(s.default);
  return s.unit ? `${text} ${s.unit}` : text;
}

export function optionRows(m: Manifest): OptionRow[] {
  const rows = m.options.map((s) => ({
    key: s.key,
    label: t(s.label),
    help: s.help ? t(s.help) : null,
    advanced: s.level === 'advanced',
    value: shown(s),
    choices: (s.choices ?? []).map((c) => t(c.label))
  }));
  return [...rows.filter((r) => !r.advanced), ...rows.filter((r) => r.advanced)];
}

export const MARK_KEY: Record<NeedKind, MessageKey> = {
  setup: 'wd.mark.setup',
  permission: 'wd.mark.permission',
  internet: 'wd.mark.internet'
};

export function sizeText(size: [number, number]): string {
  return t('wd.cells', { w: size[0], h: size[1] });
}

/** Next list index for an arrow, Home or End key. Null when the key is not a list key. */
export function stepIndex(key: string, index: number, count: number): number | null {
  if (count === 0) return null;
  if (key === 'ArrowDown') return Math.min(index + 1, count - 1);
  if (key === 'ArrowUp') return Math.max(index - 1, 0);
  if (key === 'Home') return 0;
  if (key === 'End') return count - 1;
  return null;
}
