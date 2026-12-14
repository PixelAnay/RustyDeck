// P0 page templates (BLUEPRINT.md 19.2) for "Add page" and the first-run flow. Each uses only widgets that exist and
// need no setup, so a new page works at once. Controls (needs an action list) and the AI and Work pages (need the AI
// plugins) are not here yet. Positions are on the 12 x 6 landscape grid; 'templates.test.ts' checks every entry.
import type { MessageKey } from './i18n';
import type { WidgetSeed } from './layout';
import { moreTemplates } from './templates-more';

export interface PageTemplate {
  id: string;
  name: MessageKey;
  description: MessageKey;
  /** Default page title. */
  title: MessageKey;
  /** Plugin ids whose widgets this page uses. Empty or missing means it works without plugins. */
  requires?: readonly string[];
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
    id: 'home',
    name: 'tpl.home.name',
    description: 'tpl.home.desc',
    title: 'tpl.home.title',
    widgets: [
      { type: 'clock', at: { x: 0, y: 0, w: 5, h: 3 } },
      { type: 'now-playing', at: { x: 5, y: 0, w: 7, h: 3 } },
      { type: 'metric', at: { x: 0, y: 3, w: 4, h: 3 }, options: { metric: 'sys.cpu.usage', style: 'gauge' } },
      { type: 'metric', at: { x: 4, y: 3, w: 4, h: 3 }, options: { metric: 'sys.mem.usage', style: 'gauge' } },
      { type: 'net', at: { x: 8, y: 3, w: 4, h: 3 } }
    ]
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
  },
  {
    id: 'clock',
    name: 'tpl.clock.name',
    description: 'tpl.clock.desc',
    title: 'tpl.clock.title',
    widgets: [
      { type: 'clock', at: { x: 0, y: 0, w: 8, h: 6 }, options: { seconds: true, date: true } },
      { type: 'metric', at: { x: 8, y: 0, w: 4, h: 3 }, options: { metric: 'sys.cpu.usage', style: 'tile' } },
      { type: 'metric', at: { x: 8, y: 3, w: 4, h: 3 }, options: { metric: 'sys.mem.usage', style: 'tile' } }
    ]
  }
];

/** Every template, for the Add page menu. The first-run and empty-page lists stay with the P0 	emplates. */
export const allTemplates: readonly PageTemplate[] = [...templates, ...moreTemplates];

export function findTemplate(id: string): PageTemplate | undefined {
  return allTemplates.find((t) => t.id === id);
}
