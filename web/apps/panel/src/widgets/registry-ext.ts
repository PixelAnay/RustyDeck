// Widgets added after the P0 set (M6.4, M6.7, M7, M9, M10.7). They are kept apart from registry.ts so the editor catalog test, which
// reads that file, stays in step with the editor's own manifest list until the editor adopts widget-meta.ts. registry.ts merges them.
import type { WidgetDef } from './registry';
import { imageSrc } from './image';

const text = (o: Record<string, unknown>, key: string): boolean => typeof o[key] === 'string' && (o[key] as string).trim() !== '';
const none = (): string[] => [];

const defs: WidgetDef[] = [
  { type: 'audio-mixer', titleKey: 'widget.audioMixer.name', load: () => import('./AudioMixer.svelte') as never, topics: () => ['audio.devices'] },
  { type: 'microphone', titleKey: 'widget.microphone.name', load: () => import('./Microphone.svelte') as never, topics: () => ['audio.mic'] },
  { type: 'processes', titleKey: 'widget.processes.name', load: () => import('./Processes.svelte') as never, topics: () => ['sys.procs'], every: 2000 },
  { type: 'gpu', titleKey: 'widget.gpu.name', load: () => import('./Gpu.svelte') as never, topics: () => ['sys.gpu'], every: 2000 },
  { type: 'on-air', titleKey: 'widget.onAir.name', load: () => import('./OnAir.svelte') as never, topics: () => ['sys.privacy'] },
  { type: 'pc-apps', titleKey: 'widget.pcApps.name', load: () => import('./PcApps.svelte') as never, topics: () => ['sys.apps'] },
  { type: 'power', titleKey: 'widget.power.name', load: () => import('./Power.svelte') as never, topics: () => ['sys.power'] },
  { type: 'rules', titleKey: 'widget.rules.name', load: () => import('./Rules.svelte') as never, topics: () => ['rules.state'] },
  { type: 'approvals', titleKey: 'widget.approvals.name', load: () => import('./Approvals.svelte') as never, topics: () => ['approvals'] },
  {
    type: 'custom-html',
    titleKey: 'widget.customHtml.name',
    load: () => import('./CustomHtml.svelte') as never,
    topics: none,
    setup: (o) => (text(o, 'html') ? null : 'widget.customHtml.setup')
  },
  {
    type: 'checklist',
    titleKey: 'widget.checklist.name',
    load: () => import('./Checklist.svelte') as never,
    topics: none,
    stateful: true,
    setup: (o) => (text(o, 'items') ? null : 'widget.checklist.setup')
  },
  { type: 'pomodoro', titleKey: 'widget.pomodoro.name', load: () => import('./Pomodoro.svelte') as never, topics: none, stateful: true },
  { type: 'timer', titleKey: 'widget.timer.name', load: () => import('./Timer.svelte') as never, topics: none, stateful: true },
  { type: 'analog-clock', titleKey: 'widget.analogClock.name', load: () => import('./AnalogClock.svelte') as never, topics: none },
  { type: 'world-clock', titleKey: 'widget.worldClock.name', load: () => import('./WorldClock.svelte') as never, topics: none,
    setup: (o) => (text(o, 'zones') ? null : 'widget.worldClock.setup')
  },
  { type: 'month', titleKey: 'widget.month.name', load: () => import('./Month.svelte') as never, topics: none },
  { type: 'forecast', titleKey: 'widget.forecast.name', load: () => import('./Forecast.svelte') as never, topics: () => ['weather.forecast'] },
  {
    type: 'image',
    titleKey: 'widget.image.name',
    load: () => import('./Image.svelte') as never,
    topics: none,
    setup: (o) => (imageSrc(o.src) ? null : 'widget.image.setup')
  },
  {
    type: 'stack',
    titleKey: 'widget.stack.name',
    load: () => import('./Stack.svelte') as never,
    topics: none,
    stateful: true,
    setup: (o) => (Array.isArray(o.items) && o.items.length > 0 ? null : 'widget.stack.setup')
  },
  { type: 'page-buttons', titleKey: 'widget.pageButtons.name', load: () => import('./PageButtons.svelte') as never, topics: none },
  { type: 'computers', titleKey: 'widget.computers.name', load: () => import('./Computers.svelte') as never, topics: none },
  { type: 'phone-battery', titleKey: 'widget.phoneBattery.name', load: () => import('./PhoneBattery.svelte') as never, topics: none },
  { type: 'home-assistant', titleKey: 'widget.homeAssistant.name', load: () => import('./HomeAssistant.svelte') as never, topics: () => ['ha.entities'] },
  { type: 'mqtt', titleKey: 'widget.mqtt.name', load: () => import('./Mqtt.svelte') as never, topics: () => ['mqtt.values'] },
  { type: 'obs', titleKey: 'widget.obs.name', load: () => import('./Obs.svelte') as never, topics: () => ['obs.state'] },
  { type: 'github', titleKey: 'widget.github.name', load: () => import('./Github.svelte') as never, topics: () => ['github.state'] },
  { type: 'calendar', titleKey: 'widget.calendar.name', load: () => import('./Calendar.svelte') as never, topics: () => ['calendar.agenda'] },
  { type: 'feeds', titleKey: 'widget.feeds.name', load: () => import('./Feeds.svelte') as never, topics: () => ['feeds.items'] }
];

export const extDefs: WidgetDef[] = defs.map((d) => ({ ...d, ext: true }));


