// Two small page templates for "Add page". They use only widgets that need no setup, so a new page works at once.
// The full P0 template set is M4.11. Positions are on the 12 x 6 landscape grid.
import type { MessageKey } from './i18n';
import type { WidgetSeed } from './layout';

export interface PageTemplate {
  id: string;
  name: MessageKey;
  description: MessageKey;
  /** Default page title. */
  title: MessageKey;
  widgets: readonly WidgetSeed[];
}

export const templates: readonly PageTemplate[] = [
  {
    id: 'blank',
    name: 'tpl.blank.name',
    description: 'tpl.blank.desc',
    title: 'tpl.blank.title',
    widgets: []
  },
  {
    id: 'system',
    name: 'tpl.system.name',
    description: 'tpl.system.desc',
    title: 'tpl.system.title',
    widgets: [
      { type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } },
      { type: 'metric', at: { x: 4, y: 0, w: 4, h: 3 }, options: { metric: 'sys.cpu.usage', style: 'gauge' } },
      { type: 'metric', at: { x: 8, y: 0, w: 4, h: 3 }, options: { metric: 'sys.mem.usage', style: 'gauge' } },
      { type: 'meters', at: { x: 0, y: 2, w: 4, h: 4 } },
      { type: 'net', at: { x: 4, y: 3, w: 8, h: 3 } }
    ]
  },
  {
    id: 'media',
    name: 'tpl.media.name',
    description: 'tpl.media.desc',
    title: 'tpl.media.title',
    widgets: [
      { type: 'now-playing', at: { x: 0, y: 0, w: 7, h: 4 } },
      { type: 'volume', at: { x: 7, y: 0, w: 5, h: 2 } },
      { type: 'clock', at: { x: 7, y: 2, w: 5, h: 2 } },
      { type: 'net', at: { x: 0, y: 4, w: 12, h: 2 } }
    ]
  }
];

export function findTemplate(id: string): PageTemplate | undefined {
  return templates.find((t) => t.id === id);
}
