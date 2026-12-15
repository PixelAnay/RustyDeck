// One entry per widget type: where its chunk is, which topics it needs, and what setup it is missing.
// Each `load` is a dynamic import, so Vite emits one chunk per widget and a page loads only the chunks it uses.
import type { Component } from 'svelte';
import type { WidgetContext } from '@rustydeck/sdk';
import { resolveMetric } from './metrics';
import { pushKey } from './push-key';
import { extDefs } from './registry-ext';
import { aiDefs } from './registry-ai';

// eslint-disable-next-line @typescript-eslint/no-explicit-any -- each widget has its own option type
export type WidgetComponent = Component<{ ctx: WidgetContext<any> }>;
export type Options = Record<string, unknown>;

export interface WidgetDef {
  type: string;
  /** i18n key of the default title. */
  titleKey: string;
  load: () => Promise<{ default: WidgetComponent }>;
  /** Topics the frame watches to decide between loading, stale, unavailable and error. */
  topics: (o: Options) => string[];
  /** i18n key of what is missing, or null when the widget is ready. Drives the "Needs setup" state. */
  setup?: (o: Options) => string | null;
  /** True for widgets whose strings live in messages.json, which is loaded (once) before the widget first renders. */
  ext?: boolean;
  /**
   * True for widgets that keep running state (a countdown, ticked items) and that do not format values with the owner's
   * clock or unit choice. They are not remounted when those settings change. A stack remounts only its stateless children.
   */
  stateful?: boolean;
  /** Wanted update interval in ms for the topics. */
  every?: number;
}

const text = (o: Options, key: string): boolean => typeof o[key] === 'string' && (o[key] as string).trim() !== '';

const defs: WidgetDef[] = [
  { type: 'clock', titleKey: 'widget.clock.name', load: () => import('./Clock.svelte') as never, topics: () => [] },
  {
    type: 'metric',
    titleKey: 'widget.metric.name',
    load: () => import('./Metric.svelte') as never,
    topics: (o) => {
      const r = resolveMetric(o);
      return r ? [r.topic] : [];
    },
    setup: (o) => (resolveMetric(o) ? null : 'widget.metric.setup'),
    every: 1000
  },
  // Meters show "No data" per row instead of blocking the whole widget, so the frame watches nothing.
  { type: 'meters', titleKey: 'widget.meters.name', load: () => import('./Meters.svelte') as never, topics: () => [] },
  { type: 'now-playing', titleKey: 'widget.nowPlaying.name', load: () => import('./NowPlaying.svelte') as never, topics: () => ['media.now'] },
  { type: 'volume', titleKey: 'widget.volume.name', load: () => import('./Volume.svelte') as never, topics: () => ['audio.master'] },
  {
    type: 'action-grid',
    titleKey: 'widget.actionGrid.name',
    load: () => import('./ActionGrid.svelte') as never,
    topics: () => [],
    setup: (o) => (Array.isArray(o.actions) && o.actions.length > 0 ? null : 'widget.actionGrid.setup')
  },
  {
    type: 'note',
    titleKey: 'widget.note.name',
    load: () => import('./Note.svelte') as never,
    topics: () => [],
    setup: (o) => (text(o, 'text') ? null : 'widget.note.setup')
  },
  {
    type: 'value',
    titleKey: 'widget.value.name',
    load: () => import('./Value.svelte') as never,
    topics: (o) => (pushKey(o.key) ? [`push.${pushKey(o.key)}`] : []),
    setup: (o) => (pushKey(o.key) ? null : text(o, 'key') ? 'widget.value.badKey' : 'widget.value.setup')
  },
  { type: 'inbox', titleKey: 'widget.inbox.name', load: () => import('./Inbox.svelte') as never, topics: () => ['inbox'] },
  {
    type: 'title',
    titleKey: 'widget.title.name',
    load: () => import('./Title.svelte') as never,
    topics: () => [],
    setup: (o) => (text(o, 'text') ? null : 'widget.title.setup')
  },
  { type: 'weather', titleKey: 'widget.weather.name', load: () => import('./Weather.svelte') as never, topics: () => ['weather.now'] },
  // Early layouts from the agent use type "net" with topic sys.net.
  { type: 'net', titleKey: 'widget.net.name', load: () => import('./Net.svelte') as never, topics: (o) => [typeof o.topic === 'string' ? o.topic : 'sys.net'] }
];

export const registry: ReadonlyMap<string, WidgetDef> = new Map([...defs, ...extDefs, ...aiDefs].map((d) => [d.type, d]));