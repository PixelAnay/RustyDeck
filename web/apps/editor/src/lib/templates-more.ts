// P1 page templates (BLUEPRINT.md 19.2, M9.9 and M10.9). Data only. A template with `requires` uses widgets that come from
// plugins: its page is placed as usual and shows "needs setup" until those plugins are installed and enabled.
import type { PageTemplate } from './templates';

export const moreTemplates: readonly PageTemplate[] = [
  {
    id: 'processes',
    name: 'tpl.processes.name',
    description: 'tpl.processes.desc',
    title: 'tpl.processes.title',
    widgets: [
      { type: 'processes', at: { x: 0, y: 0, w: 8, h: 6 } },
      { type: 'gpu', at: { x: 8, y: 0, w: 4, h: 3 } },
      { type: 'metric', at: { x: 8, y: 3, w: 4, h: 3 }, options: {metric: 'sys.cpu.usage',style: 'gauge'} }
    ]
  },
  {
    id: 'music',
    name: 'tpl.music.name',
    description: 'tpl.music.desc',
    title: 'tpl.music.title',
    widgets: [
      { type: 'now-playing', at: { x: 0, y: 0, w: 8, h: 4 } },
      { type: 'audio-mixer', at: { x: 8, y: 0, w: 4, h: 4 } },
      { type: 'volume', at: { x: 0, y: 4, w: 6, h: 2 } },
      { type: 'clock', at: { x: 6, y: 4, w: 6, h: 2 } }
    ]
  },
  {
    id: 'focus',
    name: 'tpl.focus.name',
    description: 'tpl.focus.desc',
    title: 'tpl.focus.title',
    widgets: [
      { type: 'pomodoro', at: { x: 0, y: 0, w: 7, h: 6 } },
      { type: 'checklist', at: { x: 7, y: 0, w: 5, h: 3 } },
      { type: 'clock', at: { x: 7, y: 3, w: 5, h: 3 } }
    ]
  },
  {
    id: 'dashboard',
    name: 'tpl.dashboard.name',
    description: 'tpl.dashboard.desc',
    title: 'tpl.dashboard.title',
    widgets: [
      { type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } },
      { type: 'weather', at: { x: 4, y: 0, w: 4, h: 2 } },
      { type: 'metric', at: { x: 8, y: 0, w: 4, h: 2 }, options: {metric: 'sys.cpu.usage',style: 'tile'} },
      { type: 'now-playing', at: { x: 0, y: 2, w: 6, h: 4 } },
      { type: 'net', at: { x: 6, y: 2, w: 6, h: 2 } },
      { type: 'meters', at: { x: 6, y: 4, w: 6, h: 2 } }
    ]
  },
  {
    id: 'feeds',
    name: 'tpl.feeds.name',
    description: 'tpl.feeds.desc',
    title: 'tpl.feeds.title',
    widgets: [
      { type: 'inbox', at: { x: 0, y: 0, w: 6, h: 6 } },
      { type: 'value', at: { x: 6, y: 0, w: 6, h: 2 }, options: {key: 'build'} },
      { type: 'value', at: { x: 6, y: 2, w: 6, h: 2 }, options: {key: 'deploy'} },
      { type: 'clock', at: { x: 6, y: 4, w: 6, h: 2 } }
    ]
  },
  {
    id: 'planner',
    name: 'tpl.planner.name',
    description: 'tpl.planner.desc',
    title: 'tpl.planner.title',
    requires: ['calendar'],
    widgets: [
      { type: 'calendar', at: { x: 0, y: 0, w: 7, h: 6 } },
      { type: 'checklist', at: { x: 7, y: 0, w: 5, h: 3 } },
      { type: 'month', at: { x: 7, y: 3, w: 5, h: 3 } }
    ]
  },
  {
    id: 'automation',
    name: 'tpl.automation.name',
    description: 'tpl.automation.desc',
    title: 'tpl.automation.title',
    widgets: [
      { type: 'rules', at: { x: 0, y: 0, w: 6, h: 4 } },
      { type: 'on-air', at: { x: 6, y: 0, w: 3, h: 2 } },
      { type: 'microphone', at: { x: 9, y: 0, w: 3, h: 2 } },
      { type: 'value', at: { x: 6, y: 2, w: 6, h: 2 }, options: {key: 'build'} },
      { type: 'inbox', at: { x: 0, y: 4, w: 8, h: 2 } },
      { type: 'power', at: { x: 8, y: 4, w: 4, h: 2 } }
    ]
  },
  {
    id: 'audio-deck',
    name: 'tpl.audioDeck.name',
    description: 'tpl.audioDeck.desc',
    title: 'tpl.audioDeck.title',
    widgets: [
      { type: 'audio-mixer', at: { x: 0, y: 0, w: 8, h: 6 } },
      { type: 'microphone', at: { x: 8, y: 0, w: 4, h: 2 } },
      { type: 'volume', at: { x: 8, y: 2, w: 4, h: 2 } },
      { type: 'now-playing', at: { x: 8, y: 4, w: 4, h: 2 } }
    ]
  },
  {
    id: 'nightstand',
    name: 'tpl.nightstand.name',
    description: 'tpl.nightstand.desc',
    title: 'tpl.nightstand.title',
    widgets: [
      { type: 'analog-clock', at: { x: 0, y: 0, w: 6, h: 6 } },
      { type: 'clock', at: { x: 6, y: 0, w: 6, h: 3 }, options: {seconds: false,date: true} },
      { type: 'weather', at: { x: 6, y: 3, w: 6, h: 3 } }
    ]
  },
  {
    id: 'daily',
    name: 'tpl.daily.name',
    description: 'tpl.daily.desc',
    title: 'tpl.daily.title',
    widgets: [
      { type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } },
      { type: 'month', at: { x: 0, y: 2, w: 4, h: 4 } },
      { type: 'checklist', at: { x: 4, y: 0, w: 5, h: 6 } },
      { type: 'weather', at: { x: 9, y: 0, w: 3, h: 3 } },
      { type: 'world-clock', at: { x: 9, y: 3, w: 3, h: 3 } }
    ]
  },
  {
    id: 'ai',
    name: 'tpl.ai.name',
    description: 'tpl.ai.desc',
    title: 'tpl.ai.title',
    requires: ['ai-claude-code', 'ai-codex'],
    widgets: [
      { type: 'ai-claude-code', at: { x: 0, y: 0, w: 7, h: 4 } },
      { type: 'ai-codex', at: { x: 7, y: 0, w: 5, h: 4 } },
      { type: 'inbox', at: { x: 0, y: 4, w: 6, h: 2 } },
      { type: 'clock', at: { x: 6, y: 4, w: 6, h: 2 } }
    ]
  },
  {
    id: 'work',
    name: 'tpl.work.name',
    description: 'tpl.work.desc',
    title: 'tpl.work.title',
    requires: ['calendar', 'ai-claude-code', 'github', 'feeds'],
    widgets: [
      { type: 'calendar', at: { x: 0, y: 0, w: 6, h: 4 } },
      { type: 'ai-claude-code', at: { x: 6, y: 0, w: 6, h: 2 } },
      { type: 'checklist', at: { x: 6, y: 2, w: 6, h: 2 } },
      { type: 'github', at: { x: 0, y: 4, w: 6, h: 2 } },
      { type: 'feeds', at: { x: 6, y: 4, w: 6, h: 2 } }
    ]
  },
];
