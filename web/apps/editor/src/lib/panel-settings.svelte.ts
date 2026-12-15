// The owner's choices for the panel: the keys of the agent's `settings` section that it publishes on `settings.public`
// and that the panel reads (web/apps/panel/src/shell/appearance.ts `parsePublic`): theme, units, clock24h, language.
// The editor's own theme is separate and stays in this browser (lib/theme.svelte.ts).
import { ApiClient, RevisionConflictError, type Versioned } from './api';
import { loadThemes } from './automation-api';
import { reasonOf } from './devices/errors';
import { t } from './i18n';

export const PANEL_THEMES = ['graphite', 'paper', 'black', 'system'] as const;
export type PanelBuiltinTheme = (typeof PANEL_THEMES)[number];
export type PanelUnits = 'metric' | 'imperial';

/** Languages offered for number and date formats. The panel ships English text only, so this changes formats, not words. */
export const PANEL_LANGUAGES: readonly { tag: string; label: string }[] = [
  { tag: 'en', label: 'English' },
  { tag: 'en-GB', label: 'English (UK)' },
  { tag: 'de', label: 'Deutsch' },
  { tag: 'fr', label: 'Français' },
  { tag: 'es', label: 'Español' },
  { tag: 'it', label: 'Italiano' },
  { tag: 'pt', label: 'Português' },
  { tag: 'nl', label: 'Nederlands' },
  { tag: 'pl', label: 'Polski' },
  { tag: 'sv', label: 'Svenska' },
  { tag: 'ja', label: '日本語' }
];

export interface PanelValues {
  theme: string;
  clock24h: boolean;
  units: PanelUnits;
  language: string;
}

type SettingsFile = Record<string, unknown>;
export type SaveStatus = 'saved' | 'pending' | 'saving' | 'error';

/** What the panel shows when the file says nothing: the agent's own defaults (config_api.rs) and the panel's Graphite. */
export function readPanelValues(data: SettingsFile): PanelValues {
  return {
    theme: typeof data.theme === 'string' && data.theme !== '' ? data.theme : 'graphite',
    clock24h: typeof data.clock24h === 'boolean' ? data.clock24h : true,
    units: typeof data.units === 'string' && /^(imperial|us|f|fahrenheit)$/i.test(data.units) ? 'imperial' : 'metric',
    language: typeof data.language === 'string' && data.language !== '' ? data.language : 'en'
  };
}

/** The theme choices in order: built-in names first, then the owner's own themes. */
export function themeChoices(userThemes: readonly string[], current: string): { value: string; user: boolean; missing: boolean }[] {
  const out = PANEL_THEMES.map((value) => ({ value: value as string, user: false, missing: false }));
  for (const name of userThemes) out.push({ value: name, user: true, missing: false });
  if (!out.some((o) => o.value === current)) out.push({ value: current, user: true, missing: true });
  return out;
}

export class PanelSettings {
  file = $state.raw<Versioned<SettingsFile> | null>(null);
  userThemes = $state.raw<string[]>([]);
  loadError = $state('');
  status = $state<SaveStatus>('saved');
  errorText = $state('');
  private api: ApiClient;
  private flushing = false;
  private dirty = false;

  constructor(api: ApiClient) {
    this.api = api;
  }

  get values(): PanelValues | null {
    return this.file ? readPanelValues(this.file.data) : null;
  }

  async load(): Promise<void> {
    this.loadError = '';
    try {
      this.file = await this.api.getConfig<SettingsFile>('settings');
    } catch (error) {
      this.loadError = reasonOf(error);
      return;
    }
    try {
      this.userThemes = (await loadThemes(this.api)).data.themes.map((x) => x.name);
    } catch {
      // Without the list the built-in themes remain; a user theme already chosen is still shown as the current value.
      this.userThemes = [];
    }
  }

  /** Changes one or more keys, keeps every other key of the file, and saves. */
  async set(patch: Partial<PanelValues>): Promise<void> {
    if (!this.file) return;
    const data: SettingsFile = { ...this.file.data };
    if (patch.theme !== undefined) data.theme = patch.theme;
    if (patch.clock24h !== undefined) data.clock24h = patch.clock24h;
    if (patch.units !== undefined) data.units = patch.units;
    if (patch.language !== undefined) data.language = patch.language;
    this.file = { ...this.file, data };
    this.status = 'pending';
    this.dirty = true;
    await this.flush();
  }

  /** Sends the current values again after a failed save that was not a conflict. */
  async retry(): Promise<void> {
    this.dirty = true;
    await this.flush();
  }

  /** One PUT at a time. A change made while one is in flight goes out right after it, with the new revision. */
  private async flush(): Promise<void> {
    if (this.flushing) return;
    this.flushing = true;
    try {
      while (this.dirty && this.file) {
        this.dirty = false;
        this.status = 'saving';
        const sent = this.file;
        try {
          const saved = await this.api.putConfig<SettingsFile>('settings', sent.data, sent.revision);
          // Keep a newer local edit, take only the revision.
          this.file = this.dirty && this.file ? { revision: saved.revision, data: this.file.data } : saved;
          if (!this.dirty) this.status = 'saved';
        } catch (error) {
          this.dirty = false;
          this.status = 'error';
          if (error instanceof RevisionConflictError) {
            this.errorText = t('api.conflict');
            await this.load();
          } else {
            this.errorText = t('auto.err.save', { reason: reasonOf(error) });
          }
        }
      }
    } finally {
      this.flushing = false;
    }
  }
}
