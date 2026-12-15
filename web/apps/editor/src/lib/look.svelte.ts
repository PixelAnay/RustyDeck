// Loads and saves the per-widget look through the same section saver as Settings, Appearance.
import type { ApiClient, Versioned } from './api';
import { loadAppearance, loadFonts, saveAppearance } from './automation-api';
import { cleanAppearance, type Appearance, type AppearanceFile, type FontEntry } from './appearance';
import { reasonOf } from './devices/errors';
import { inheritedLook, withWidgetLook } from './look';
import { SectionSaver, type SaveState } from './section-saver';

export class LookState {
  file = $state.raw<Versioned<AppearanceFile> | null>(null);
  fonts = $state.raw<FontEntry[]>([]);
  status = $state<SaveState>('saved');
  errorText = $state('');
  loadError = $state('');
  /** The override a "Reset all" removed, so it can be put back. */
  undo = $state.raw<{ key: string; prev: Appearance } | null>(null);

  private started = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly saver: SectionSaver<AppearanceFile>;

  constructor(
    private readonly api: ApiClient,
    private readonly delay = 300
  ) {
    this.saver = new SectionSaver<AppearanceFile>({
      current: () => this.file,
      replace: (next) => (this.file = next),
      put: (data, revision) => saveAppearance(this.api, data, revision),
      reload: () => this.load(),
      status: (state, text) => {
        this.status = state;
        this.errorText = text;
      }
    });
  }

  /** Loads once, on first use. */
  ensureLoaded(): void {
    if (this.started) return;
    this.started = true;
    void this.load();
    void this.loadFontList();
  }

  async load(): Promise<void> {
    this.loadError = '';
    try {
      this.file = await loadAppearance(this.api);
    } catch (error) {
      this.loadError = reasonOf(error);
    }
  }

  private async loadFontList(): Promise<void> {
    try {
      this.fonts = await loadFonts(this.api);
    } catch {
      // Without a font list the built-in fonts are the only choices.
      this.fonts = [];
    }
  }

  ownOf(key: string): Appearance {
    return this.file?.data.widgets[key] ?? {};
  }

  inheritedFor(pageId: string): Appearance {
    return this.file ? inheritedLook(this.file.data, pageId) : {};
  }

  set(key: string, next: Appearance): void {
    if (!this.file) return;
    this.undo = null;
    this.write(key, cleanAppearance(next));
  }

  resetAll(key: string): void {
    const prev = this.ownOf(key);
    if (Object.keys(prev).length === 0) return;
    this.write(key, {});
    this.undo = { key, prev };
  }

  undoReset(): void {
    const u = this.undo;
    if (!u) return;
    this.write(u.key, u.prev);
    this.undo = null;
  }

  retry(): void {
    void this.saver.changed();
  }

  private write(key: string, next: Appearance): void {
    if (!this.file) return;
    this.file = { ...this.file, data: withWidgetLook(this.file.data, key, next) };
    this.status = 'pending';
    clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.saver.changed(), this.delay);
  }

  /** Sends a pending edit now. */
  async flush(): Promise<void> {
    if (this.status !== 'pending') return;
    clearTimeout(this.timer);
    await this.saver.changed();
  }
}
