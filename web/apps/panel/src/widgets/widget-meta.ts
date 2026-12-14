// Catalog metadata of the widgets in registry-ext.ts, for the editor (BLUEPRINT.md 13.1). Strings are keys of messages.json.
// widget-meta.test.ts keeps this list, the registry and the messages in step. The editor merges `extMeta` into its catalog.
import type { WidgetMeta, WidgetOptionMeta } from '@rustydeck/sdk';

const label: WidgetOptionMeta = { key: 'label', type: 'text', label: 'opt.label', help: 'opt.label.help', level: 'advanced' };
const nm = (k: string): string => `widget.${k}.name`;
const ds = (k: string): string => `widget.${k}.desc`;
type M = Omit<WidgetMeta, 'name' | 'description' | 'needs' | 'options' | 'actions' | 'topics'> & Partial<Pick<WidgetMeta, 'needs' | 'options' | 'actions' | 'topics'>> & { id: string };
const make = ({ id, ...m }: M): WidgetMeta => ({ name: nm(id), description: ds(id), needs: [], options: [label], actions: [], topics: [], ...m });
const perm = (text: string) => ({ kind: 'permission' as const, text });
const plugin = (text: string) => ({ kind: 'plugin' as const, text });
const win: WidgetMeta['platforms'] = ['windows'];

export const extMeta: readonly WidgetMeta[] = [
  make({ id: 'audioMixer', type: 'audio-mixer', category: 'media', keywords: ['audio', 'apps', 'volume', 'mixer', 'output'], size: { default: [6, 3], min: [4, 2], max: [12, 6] }, needs: [perm('need.audio')], topics: ['audio.devices'], actions: ['audio.session.set', 'audio.session.mute', 'audio.default.set'], platforms: win,
    options: [{ key: 'view', type: 'segmented', label: 'widget.audioMixer.opt.view', level: 'basic', default: 'apps', choices: [{ value: 'apps', label: 'widget.audioMixer.view.apps' }, { value: 'devices', label: 'widget.audioMixer.view.devices' }] }, label] }),
  make({ id: 'microphone', type: 'microphone', category: 'media', keywords: ['mic', 'mute', 'input', 'meeting'], size: { default: [4, 2], min: [3, 2], max: [12, 6] }, needs: [perm('need.audio')], topics: ['audio.mic'], actions: ['mic.mute', 'mic.set'], platforms: win }),
  make({ id: 'processes', type: 'processes', category: 'computer', keywords: ['task', 'cpu', 'memory', 'top'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, topics: ['sys.procs'],
    options: [{ key: 'sort', type: 'segmented', label: 'widget.processes.opt.sort', level: 'basic', default: 'cpu', choices: [{ value: 'cpu', label: 'widget.processes.sort.cpu' }, { value: 'memory', label: 'widget.processes.sort.memory' }] }, label] }),
  make({ id: 'gpu', type: 'gpu', category: 'computer', keywords: ['graphics', 'vram', 'nvidia', 'amd'], size: { default: [4, 2], min: [3, 2], max: [12, 6] }, topics: ['sys.gpu'] }),
  make({ id: 'onAir', type: 'on-air', category: 'computer', keywords: ['mic', 'camera', 'meeting', 'busy'], size: { default: [4, 2], min: [3, 1], max: [12, 6] }, needs: [perm('need.presence')], topics: ['sys.privacy'] }),
  make({ id: 'pcApps', type: 'pc-apps', category: 'control', keywords: ['window', 'switch', 'focus', 'running'], size: { default: [6, 3], min: [4, 2], max: [12, 6] }, topics: ['sys.apps'] }),
  make({ id: 'power', type: 'power', category: 'control', keywords: ['shutdown', 'restart', 'sleep', 'lock'], size: { default: [6, 2], min: [4, 2], max: [12, 6] }, topics: ['sys.power'] }),
  make({ id: 'rules', type: 'rules', category: 'control', keywords: ['automation', 'pause', 'when'], size: { default: [6, 3], min: [4, 2], max: [12, 6] }, topics: ['rules.state'] }),
  make({ id: 'approvals', type: 'approvals', category: 'ai', keywords: ['claude', 'codex', 'permission', 'allow', 'deny', 'ai'], size: { default: [6, 3], min: [4, 2], max: [12, 6] }, topics: ['approvals'], actions: ['approval.answer', 'approval.answerHigh', 'hold.begin'], needs: [plugin('need.aiPlugin')] }),
  make({ id: 'customHtml', type: 'custom-html', category: 'info', keywords: ['html', 'javascript', 'plugin', 'sandbox'], size: { default: [4, 3], min: [2, 1], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.html' }],
    options: [{ key: 'html', type: 'textarea', label: 'widget.customHtml.opt.html', level: 'basic' }, { key: 'reads', type: 'text', label: 'widget.customHtml.opt.reads', help: 'widget.customHtml.opt.reads.help', level: 'basic' }, { key: 'actions', type: 'text', label: 'widget.customHtml.opt.actions', help: 'widget.customHtml.opt.actions.help', level: 'basic' }, label] }),
  make({ id: 'checklist', type: 'checklist', category: 'info', keywords: ['todo', 'tasks', 'list'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.items' }],
    options: [{ key: 'items', type: 'textarea', label: 'widget.checklist.opt.items', level: 'basic' }, label] }),
  make({ id: 'pomodoro', type: 'pomodoro', category: 'time', keywords: ['focus', 'work', 'break'], size: { default: [4, 3], min: [3, 2], max: [12, 6] },
    options: [{ key: 'workMin', type: 'number', label: 'widget.pomodoro.opt.work', level: 'basic', default: 25, min: 1, max: 180 }, { key: 'breakMin', type: 'number', label: 'widget.pomodoro.opt.break', level: 'basic', default: 5, min: 1, max: 180 }, { key: 'longMin', type: 'number', label: 'widget.pomodoro.opt.long', level: 'advanced', default: 15, min: 1, max: 180 }, label] }),
  make({ id: 'timer', type: 'timer', category: 'time', keywords: ['countdown', 'alarm', 'minutes'], size: { default: [4, 3], min: [3, 2], max: [12, 6] },
    options: [{ key: 'presets', type: 'text', label: 'widget.timer.opt.presets', help: 'widget.timer.opt.presets.help', level: 'basic', default: '1, 5, 10' }, label] }),
  make({ id: 'analogClock', type: 'analog-clock', category: 'time', keywords: ['clock', 'face', 'hands'], size: { default: [3, 3], min: [2, 2], max: [8, 6] },
    options: [{ key: 'seconds', type: 'toggle', label: 'widget.clock.opt.seconds', level: 'basic', default: false }, label] }),
  make({ id: 'worldClock', type: 'world-clock', category: 'time', keywords: ['time zone', 'timezone', 'cities'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.zones' }],
    options: [{ key: 'zones', type: 'textarea', label: 'widget.worldClock.opt.zones', help: 'widget.worldClock.opt.zones.help', level: 'basic' }, { key: 'hour12', type: 'toggle', label: 'widget.clock.opt.hour12', level: 'advanced' }, label] }),
  make({ id: 'month', type: 'month', category: 'time', keywords: ['calendar', 'date', 'days'], size: { default: [4, 4], min: [3, 3], max: [8, 6] },
    options: [{ key: 'weekStart', type: 'segmented', label: 'widget.month.opt.weekStart', level: 'basic', default: 'mon', choices: [{ value: 'mon', label: 'widget.month.mon' }, { value: 'sun', label: 'widget.month.sun' }] }, label] }),
  make({ id: 'forecast', type: 'forecast', category: 'info', keywords: ['weather', 'days', 'rain'], size: { default: [6, 2], min: [4, 2], max: [12, 6] }, needs: [{ kind: 'internet', text: 'need.internet' }], topics: ['weather.forecast'],
    options: [{ key: 'units', type: 'segmented', label: 'widget.weather.opt.units', level: 'basic', default: 'C', choices: [{ value: 'C', label: 'units.c' }, { value: 'F', label: 'units.f' }] }, { key: 'days', type: 'number', label: 'widget.forecast.opt.days', level: 'advanced', default: 5, min: 1, max: 7 }, label] }),
  make({ id: 'image', type: 'image', category: 'info', keywords: ['picture', 'photo', 'logo'], size: { default: [4, 3], min: [1, 1], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.image' }],
    options: [{ key: 'src', type: 'text', label: 'widget.image.opt.src', help: 'widget.image.opt.src.help', level: 'basic' }, { key: 'fit', type: 'segmented', label: 'widget.image.opt.fit', level: 'basic', default: 'contain', choices: [{ value: 'contain', label: 'widget.image.fit.contain' }, { value: 'cover', label: 'widget.image.fit.cover' }] }, label] }),
  make({ id: 'stack', type: 'stack', category: 'control', keywords: ['smart stack', 'rotate', 'group'], size: { default: [4, 3], min: [2, 1], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.stack' }],
    options: [{ key: 'interval', type: 'number', label: 'widget.stack.opt.interval', help: 'widget.stack.opt.interval.help', level: 'basic', default: 0, min: 0, max: 600 }] }),
  make({ id: 'pageButtons', type: 'page-buttons', category: 'control', keywords: ['navigate', 'pages', 'goto'], size: { default: [6, 2], min: [3, 1], max: [12, 6] } }),
  make({ id: 'computers', type: 'computers', category: 'control', keywords: ['pc', 'switch', 'paired'], size: { default: [4, 2], min: [3, 1], max: [12, 6] }, needs: [{ kind: 'phone', text: 'need.phone' }] }),
  make({ id: 'phoneBattery', type: 'phone-battery', category: 'info', keywords: ['battery', 'charge', 'phone'], size: { default: [3, 2], min: [2, 1], max: [12, 6] }, needs: [{ kind: 'phone', text: 'need.phone' }] }),
  make({ id: 'homeAssistant', type: 'home-assistant', category: 'integration', keywords: ['smart home', 'lights', 'sensors'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.haPlugin' }], topics: ['ha.entities'], actions: ['ha.toggle'],
    options: [{ key: 'entities', type: 'textarea', label: 'widget.homeAssistant.opt.entities', help: 'widget.homeAssistant.opt.entities.help', level: 'basic' }, label] }),
  make({ id: 'mqtt', type: 'mqtt', category: 'integration', keywords: ['broker', 'sensor', 'iot'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.mqttPlugin' }], topics: ['mqtt.values'], actions: ['mqtt.publish'],
    options: [{ key: 'topics', type: 'textarea', label: 'widget.mqtt.opt.topics', help: 'widget.mqtt.opt.topics.help', level: 'basic' }, { key: 'publish', type: 'textarea', label: 'widget.mqtt.opt.publish', help: 'widget.mqtt.opt.publish.help', level: 'advanced' }, label] }),
  make({ id: 'obs', type: 'obs', category: 'integration', keywords: ['stream', 'record', 'scene'], size: { default: [6, 3], min: [4, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.obsPlugin' }], topics: ['obs.state'], actions: ['obs.setScene', 'obs.record', 'obs.stream'] }),
  make({ id: 'github', type: 'github', category: 'integration', keywords: ['pull request', 'ci', 'issues', 'build'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.githubPlugin' }, { kind: 'internet', text: 'need.internet' }], topics: ['github.state'] }),
  make({ id: 'calendar', type: 'calendar', category: 'integration', keywords: ['events', 'meetings', 'ics', 'agenda'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.calendarPlugin' }], topics: ['calendar.agenda'],
    options: [{ key: 'soonMin', type: 'number', label: 'widget.calendar.opt.soon', help: 'widget.calendar.opt.soon.help', level: 'advanced', default: 10, min: 1, max: 120 }, label] }),
  make({ id: 'feeds', type: 'feeds', category: 'integration', keywords: ['rss', 'news', 'atom'], size: { default: [4, 3], min: [3, 2], max: [12, 6] }, needs: [{ kind: 'setup', text: 'need.feedsPlugin' }, { kind: 'internet', text: 'need.internet' }], topics: ['feeds.items'] })
];


