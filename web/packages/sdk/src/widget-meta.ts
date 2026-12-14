// Metadata the editor reads for a widget type (BLUEPRINT.md 13.1). Text fields are i18n keys of the panel's message table.
// The panel keeps its list in web/apps/panel/src/widgets/widget-meta.ts and a test keeps it in step with the registry.

export type WidgetCategory = 'computer' | 'media' | 'time' | 'info' | 'control' | 'ai' | 'integration';
export type WidgetNeedKind = 'setup' | 'permission' | 'internet' | 'plugin' | 'phone';
export type WidgetOptionType = 'text' | 'textarea' | 'number' | 'select' | 'segmented' | 'toggle';

export interface WidgetOptionMeta {
  key: string;
  type: WidgetOptionType;
  /** i18n key. */
  label: string;
  help?: string;
  level: 'basic' | 'advanced';
  default?: string | number | boolean;
  choices?: ReadonlyArray<{ value: string; label: string }>;
  min?: number;
  max?: number;
  step?: number;
  placeholder?: string;
}

export interface WidgetMeta {
  type: string;
  /** i18n keys. */
  name: string;
  description: string;
  category: WidgetCategory;
  keywords: readonly string[];
  size: { default: [number, number]; min: [number, number]; max: [number, number] };
  needs: ReadonlyArray<{ kind: WidgetNeedKind; text: string }>;
  options: readonly WidgetOptionMeta[];
  initial?: Record<string, unknown>;
  /** Topics the widget reads, with `$option` placeholders as in BLUEPRINT.md 13.1. */
  topics: readonly string[];
  /** Action ids the widget calls. The agent checks them against its registry. */
  actions: readonly string[];
  platforms?: ReadonlyArray<'windows' | 'linux' | 'macos'>;
}
