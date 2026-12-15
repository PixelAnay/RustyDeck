// The "Widgets on this page" list: one row per widget, in the order they are stored.
import { manifestOf, type Manifest } from './catalog';
import { t } from './i18n';
import type { EWidget } from './layout';

export interface WidgetRow {
  id: string;
  name: string;
  /** Type name and size in cells, for example "Metric, 4 by 3". */
  hint: string;
  manifest: Manifest | undefined;
}

export function widgetRows(widgets: readonly EWidget[], nameOf: (w: EWidget) => string): WidgetRow[] {
  return widgets.map((w) => {
    const manifest = manifestOf(w.type);
    const kind = manifest ? t(manifest.name) : w.type;
    return { id: w.id, name: nameOf(w), hint: t('lw.hint', { kind, w: w.at.w, h: w.at.h }), manifest };
  });
}
