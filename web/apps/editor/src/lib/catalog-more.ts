// Widgets from the M6 to M10 work (BLUEPRINT.md 19). Data only: the panel registry decides which of these render.
// 'catalog.test.ts' allows a type here that the panel does not register yet, and only those listed in PLANNED_TYPES.
import type { Manifest, OptionSchema } from './catalog';

const LABEL: OptionSchema = { key: 'label', type: 'text', label: 'opt.label', help: 'opt.label.help', level: 'basic' };

export const PLANNED_TYPES: readonly string[] = ['audio-mixer', 'microphone', 'processes', 'gpu', 'on-air', 'pc-apps', 'power', 'rules', 'checklist', 'pomodoro', 'timer', 'analog-clock', 'world-clock', 'month', 'home-assistant', 'mqtt', 'obs', 'github', 'calendar', 'feeds', 'ai-claude-code', 'ai-codex'];

export const moreManifests: readonly Manifest[] = [
  {
    type: 'audio-mixer',
    name: 'widget.audioMixer.name',
    description: 'widget.audioMixer.desc',
    category: 'media',
    keywords: ['volume','apps','sound','mix'],
    size: { default: [6,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'microphone',
    name: 'widget.microphone.name',
    description: 'widget.microphone.desc',
    category: 'control',
    keywords: ['mic','mute','input'],
    size: { default: [3,2], min: [2,1], max: [6,3] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'processes',
    name: 'widget.processes.name',
    description: 'widget.processes.desc',
    category: 'computer',
    keywords: ['task','cpu','memory','top','apps'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'sort', type: 'segmented', label: 'widget.processes.opt.sort', level: 'basic', default: 'cpu', choices: [{ value: 'cpu', label: 'widget.processes.sort.cpu' }, { value: 'memory', label: 'widget.processes.sort.memory' }] }, { key: 'count', type: 'number', label: 'widget.processes.opt.count', level: 'basic', default: 5, min: 3, max: 15, step: 1 }]
  },
  {
    type: 'gpu',
    name: 'widget.gpu.name',
    description: 'widget.gpu.desc',
    category: 'computer',
    keywords: ['graphics','video','nvidia','amd','vram'],
    size: { default: [4,2], min: [3,1], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'on-air',
    name: 'widget.onAir.name',
    description: 'widget.onAir.desc',
    category: 'info',
    keywords: ['meeting','recording','camera','mic','busy'],
    size: { default: [3,2], min: [2,1], max: [6,3] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'pc-apps',
    name: 'widget.pcApps.name',
    description: 'widget.pcApps.desc',
    category: 'control',
    keywords: ['windows','switch','launcher','programs'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'power',
    name: 'widget.power.name',
    description: 'widget.power.desc',
    category: 'control',
    keywords: ['lock','sleep','shutdown','display'],
    size: { default: [4,2], min: [2,1], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'rules',
    name: 'widget.rules.name',
    description: 'widget.rules.desc',
    category: 'control',
    keywords: ['automation','pause','when','if'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'checklist',
    name: 'widget.checklist.name',
    description: 'widget.checklist.desc',
    category: 'info',
    keywords: ['todo','tasks','list'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'items', type: 'textarea', label: 'widget.checklist.opt.items', help: 'widget.checklist.opt.items.help', level: 'basic' }]
  },
  {
    type: 'pomodoro',
    name: 'widget.pomodoro.name',
    description: 'widget.pomodoro.desc',
    category: 'time',
    keywords: ['pomodoro','focus','work','break'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'work', type: 'number', label: 'widget.pomodoro.opt.work', level: 'basic', default: 25, min: 1, max: 180, step: 1, unit: 'min' }, { key: 'rest', type: 'number', label: 'widget.pomodoro.opt.rest', level: 'basic', default: 5, min: 1, max: 60, step: 1, unit: 'min' }]
  },
  {
    type: 'timer',
    name: 'widget.timer.name',
    description: 'widget.timer.desc',
    category: 'time',
    keywords: ['countdown','alarm','kitchen'],
    size: { default: [3,2], min: [2,1], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'minutes', type: 'number', label: 'widget.timer.opt.minutes', level: 'basic', default: 5, min: 1, max: 600, step: 1, unit: 'min' }]
  },
  {
    type: 'analog-clock',
    name: 'widget.analogClock.name',
    description: 'widget.analogClock.desc',
    category: 'time',
    keywords: ['clock','watch','dial','face'],
    size: { default: [4,4], min: [2,2], max: [12,6] },
    needs: [],
    options: [LABEL]
  },
  {
    type: 'world-clock',
    name: 'widget.worldClock.name',
    description: 'widget.worldClock.desc',
    category: 'time',
    keywords: ['time zone','city','utc','travel'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'zones', type: 'textarea', label: 'widget.worldClock.opt.zones', help: 'widget.worldClock.opt.zones.help', level: 'basic' }]
  },
  {
    type: 'month',
    name: 'widget.month.name',
    description: 'widget.month.desc',
    category: 'time',
    keywords: ['calendar','date','week','day'],
    size: { default: [4,4], min: [3,3], max: [12,6] },
    needs: [],
    options: [LABEL, { key: 'weekStart', type: 'segmented', label: 'widget.month.opt.weekStart', level: 'basic', default: 'mon', choices: [{ value: 'mon', label: 'widget.month.week.mon' }, { value: 'sun', label: 'widget.month.week.sun' }] }]
  },
  {
    type: 'home-assistant',
    name: 'widget.homeAssistant.name',
    description: 'widget.homeAssistant.desc',
    category: 'control',
    keywords: ['home','smart','lights','sensor'],
    size: { default: [4,3], min: [2,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }],
    options: [LABEL]
  },
  {
    type: 'mqtt',
    name: 'widget.mqtt.name',
    description: 'widget.mqtt.desc',
    category: 'info',
    keywords: ['broker','iot','topic','sensor'],
    size: { default: [4,2], min: [2,1], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }],
    options: [LABEL]
  },
  {
    type: 'obs',
    name: 'widget.obs.name',
    description: 'widget.obs.desc',
    category: 'control',
    keywords: ['stream','record','scene','twitch'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }],
    options: [LABEL]
  },
  {
    type: 'github',
    name: 'widget.github.name',
    description: 'widget.github.desc',
    category: 'info',
    keywords: ['git','ci','pull request','repo','actions'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }, { kind: 'internet', text: 'need.internet' }],
    options: [LABEL]
  },
  {
    type: 'calendar',
    name: 'widget.calendar.name',
    description: 'widget.calendar.desc',
    category: 'info',
    keywords: ['agenda','meeting','events','schedule'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }, { kind: 'internet', text: 'need.internet' }],
    options: [LABEL]
  },
  {
    type: 'feeds',
    name: 'widget.feeds.name',
    description: 'widget.feeds.desc',
    category: 'info',
    keywords: ['rss','news','atom','headlines'],
    size: { default: [4,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }, { kind: 'internet', text: 'need.internet' }],
    options: [LABEL]
  },
  {
    type: 'ai-claude-code',
    name: 'widget.aiClaudeCode.name',
    description: 'widget.aiClaudeCode.desc',
    category: 'info',
    keywords: ['ai','claude','coding','session','approve'],
    size: { default: [6,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }],
    options: [LABEL]
  },
  {
    type: 'ai-codex',
    name: 'widget.aiCodex.name',
    description: 'widget.aiCodex.desc',
    category: 'info',
    keywords: ['ai','codex','openai','coding','session'],
    size: { default: [6,3], min: [3,2], max: [12,6] },
    needs: [{ kind: 'setup', text: 'need.plugin' }],
    options: [LABEL]
  },
];
