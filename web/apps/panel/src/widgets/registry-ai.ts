// The AI session widgets. The editor lists them in its own catalog (catalog-more.ts), so they are kept out of registry-ext.ts,
// whose entries the editor takes from widget-meta.ts. Topics come from the first-party plugins (docs/PLUGINS.md section 10).
import type { WidgetDef } from './registry';

export const aiDefs: WidgetDef[] = [
  { type: 'ai-claude-code', titleKey: 'widget.aiClaudeCode.name', load: () => import('./AiClaudeCode.svelte') as never, topics: () => ['plugin.ai-claude-code.sessions'], ext: true },
  { type: 'ai-codex', titleKey: 'widget.aiCodex.name', load: () => import('./AiCodex.svelte') as never, topics: () => ['plugin.ai-codex.sessions'], ext: true }
];