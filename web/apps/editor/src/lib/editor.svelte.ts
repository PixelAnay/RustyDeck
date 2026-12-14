// Reactive state of the layout editor: the document, selection, undo, saving and history.
// All rules live in the pure modules (layout, canvas, options, undo, sync, versions); this class wires them to Svelte.
import type { ApiClient } from './api';
import { itemsOf, moveBy, resizeBy, type Item, type Limits } from './canvas';
import { initialOptions, manifestOf } from './catalog';
import { t } from './i18n';
import {
  addPage,
  addWidget,
  deletePage,
  docsEqual,
  duplicateWidget,
  findPage,
  movePage,
  parseLayout,
  removeWidget,
  renamePage,
  serializeLayout,
  setPageHidden,
  setWidgetOptions,
  setWidgetRects,
  type EDoc,
  type EPage,
  type EWidget,
  type Options
} from './layout';
import { applyField, resetField } from './options';
import { LayoutSync, type SaveState } from './sync';
import { findTemplate } from './templates';
import { UndoStack } from './undo';
import { VersionStore, type KeyValueStorage, type Version } from './versions';
import type { OptionSchema } from './catalog';

export const SECTION = 'layouts/default';
const EMPTY: EDoc = { grid: { cols: 12, rows: 6 }, pages: [], extra: {} };

export type LoadState = 'loading' | 'error' | 'ready';

export class EditorState {
  load = $state<LoadState>('loading');
  doc = $state.raw<EDoc>(EMPTY);
  pageId = $state<string | null>(null);
  selectedId = $state<string | null>(null);
  save = $state<SaveState>('saved');
  /** Text for the polite live region: what the last keyboard or pointer action did. */
  announce = $state('');
  /** A message with an optional Undo, for destructive actions. */
  notice = $state<{ text: string; undo: boolean } | null>(null);
  versions = $state.raw<Version[]>([]);
  fieldErrors = $state<Record<string, string>>({});
  /** Asks the canvas to move keyboard focus: to a widget box, or to the canvas itself when id is null. */
  focusRequest = $state<{ id: string | null; n: number }>({ id: null, n: 0 });
  canUndo = $state(false);
  canRedo = $state(false);
  /** The agent's copy while a conflict is open. */
  theirs = $state.raw<EDoc | null>(null);
  /** Called with the layout the preview should show, on every change. */
  onPreview: ((layout: Record<string, unknown>) => void) | null = null;

  private undoStack = new UndoStack<EDoc>(EMPTY);
  private sync: LayoutSync | null = null;
  private readonly versionStore: VersionStore;
  private noticeTimer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private readonly api: ApiClient,
    storage: KeyValueStorage | null,
    private readonly debounceMs = 300,
    scope = 'live'
  ) {
    this.versionStore = new VersionStore(storage, `rustydeck.editor.history.${scope}.${SECTION}`);
  }

  get page(): EPage | undefined {
    return findPage(this.doc, this.pageId);
  }
  get selected(): EWidget | undefined {
    return this.page?.widgets.find((w) => w.id === this.selectedId);
  }

  async init(): Promise<void> {
    this.load = 'loading';
    try {
      const file = await this.api.getConfig<unknown>(SECTION);
      this.attach(parseLayout(file.data), file.revision);
      this.load = 'ready';
    } catch {
      this.load = 'error';
    }
  }

  dispose(): void {
    this.sync?.dispose();
    if (this.noticeTimer !== null) clearTimeout(this.noticeTimer);
  }

  private attach(doc: EDoc, revision: string): void {
    this.sync?.dispose();
    this.undoStack = new UndoStack(doc);
    this.sync = new LayoutSync(
      {
        put: (data, rev) => this.api.putConfig(SECTION, data, rev),
        fetchCurrent: () => this.api.getConfig<unknown>(SECTION),
        onState: (s) => {
          this.save = s;
          if (s === 'conflict' && this.sync?.theirs) this.theirs = parseLayout(this.sync.theirs.data);
          if (s !== 'conflict') this.theirs = null;
        },
        onSaved: (saved) => {
          this.versions = this.versionStore.record(saved);
        },
        debounceMs: this.debounceMs
      },
      revision
    );
    this.doc = doc;
    this.pageId = doc.pages[0]?.id ?? null;
    this.selectedId = null;
    this.save = 'saved';
    this.versions = this.versionStore.list();
    if (this.versions.length === 0) this.versions = this.versionStore.record(doc);
    this.syncFlags();
    this.pushPreview();
  }

  // ---- change plumbing ----

  private syncFlags(): void {
    this.canUndo = this.undoStack.canUndo;
    this.canRedo = this.undoStack.canRedo;
  }

  /** Records `next` as one undo step and queues it for saving. */
  private commit(next: EDoc, merge: string | null = null): boolean {
    if (!this.undoStack.commit(next, merge, docsEqual)) return false;
    this.apply(next);
    return true;
  }

  private apply(next: EDoc, save = true): void {
    const prevIdx = this.doc.pages.findIndex((p) => p.id === this.pageId);
    this.doc = next;
    if (!findPage(next, this.pageId)) this.pageId = next.pages[Math.min(Math.max(prevIdx, 0), next.pages.length - 1)]?.id ?? null;
    if (this.selectedId !== null && !this.page?.widgets.some((w) => w.id === this.selectedId)) this.selectedId = null;
    this.fieldErrors = {};
    this.syncFlags();
    if (save) this.sync?.schedule(next);
    this.pushPreview();
  }

  private say(text: string): void {
    // A repeated message must still be announced, so a zero width space makes the text differ.
    this.announce = this.announce === text ? text + '\u200b' : text;
  }

  private flash(text: string, undo: boolean): void {
    this.notice = { text, undo };
    if (this.noticeTimer !== null) clearTimeout(this.noticeTimer);
    this.noticeTimer = setTimeout(() => (this.notice = null), 8000);
  }

  requestFocus(id: string | null): void {
    this.focusRequest = { id, n: this.focusRequest.n + 1 };
  }

  dismissNotice(): void {
    this.notice = null;
  }

  /** The layout the preview shows: the selected page only, so the panel opens on the page being edited. */
  previewLayout(): Record<string, unknown> {
    const full = serializeLayout(this.doc);
    const pages = (full.pages as Array<Record<string, unknown>>).filter((p) => p.id === this.pageId);
    return { ...full, pages: pages.map((p) => ({ ...p, hidden: undefined })) };
  }

  pushPreview(): void {
    this.onPreview?.(this.previewLayout());
  }

  // ---- selection ----

  selectPage(id: string): void {
    if (!findPage(this.doc, id)) return;
    this.pageId = id;
    this.selectedId = null;
    this.pushPreview();
  }

  select(id: string | null): void {
    this.selectedId = id;
    this.fieldErrors = {};
  }

  // ---- widgets ----

  limitsOf(w: EWidget): Limits {
    const m = manifestOf(w.type);
    return m ? { min: m.size.min, max: m.size.max } : { min: [1, 1], max: [Infinity, Infinity] };
  }

  nameOf(w: EWidget): string {
    const label = w.options.label;
    if (typeof label === 'string' && label !== '') return label;
    const m = manifestOf(w.type);
    return m ? t(m.name) : w.type;
  }

  addWidgetOfType(type: string): boolean {
    const m = manifestOf(type);
    const page = this.page;
    if (!m || !page) {
      this.say(t('canvas.noPage'));
      return false;
    }
    const added = addWidget(this.doc, page.id, type, { w: m.size.default[0], h: m.size.default[1] }, initialOptions(m));
    if (!added) {
      this.say(t('canvas.full'));
      return false;
    }
    this.undoStack.seal();
    this.commit(added.doc);
    this.selectedId = added.widgetId;
    this.requestFocus(added.widgetId);
    const w = added.doc.pages.find((p) => p.id === page.id)?.widgets.find((x) => x.id === added.widgetId);
    this.say(t('canvas.added', { name: t(m.name), where: w ? this.where(w) : '' }));
    return true;
  }

  where(w: EWidget): string {
    return t('canvas.where', { col: w.at.x + 1, row: w.at.y + 1, w: w.at.w, h: w.at.h });
  }

  /** Arrow keys. One cell per press. */
  nudge(dx: number, dy: number): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    const next = moveBy(itemsOf(page.widgets), w.id, dx, dy, this.doc.grid);
    this.applyItems(next, w, `kb:move:${w.id}`, 'canvas.moved');
  }

  /** Shift and arrow keys. Grows or shrinks by one cell. */
  resize(dw: number, dh: number): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    const next = resizeBy(itemsOf(page.widgets), w.id, dw, dh, this.doc.grid, this.limitsOf(w));
    this.applyItems(next, w, `kb:resize:${w.id}`, 'canvas.resized');
  }

  /** The end of a pointer gesture or a keyboard step. `null` means the move was refused. */
  applyItems(next: Item[] | null, w: EWidget, merge: string | null, key: 'canvas.moved' | 'canvas.resized' | 'canvas.swapped', other?: string): boolean {
    const page = this.page;
    if (!page) return false;
    if (!next) {
      this.say(t('canvas.refused'));
      return false;
    }
    if (merge === null) this.undoStack.seal();
    this.commit(setWidgetRects(this.doc, page.id, next), merge);
    const now = this.page?.widgets.find((x) => x.id === w.id);
    this.say(t(key, { name: this.nameOf(w), where: now ? this.where(now) : '', other: other ?? '' }));
    return true;
  }

  removeSelected(): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    this.undoStack.seal();
    this.commit(removeWidget(this.doc, page.id, w.id));
    this.selectedId = null;
    this.requestFocus(null);
    this.say(t('canvas.removed', { name: this.nameOf(w) }));
  }

  duplicateSelected(): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    const copy = duplicateWidget(this.doc, page.id, w.id);
    if (!copy) {
      this.say(t('canvas.full'));
      return;
    }
    this.undoStack.seal();
    this.commit(copy.doc);
    this.selectedId = copy.widgetId;
    this.requestFocus(copy.widgetId);
    this.say(t('canvas.duplicated', { name: this.nameOf(w) }));
  }

  // ---- options ----

  setOption(schema: OptionSchema, input: string | boolean): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    const result = applyField(w.options, schema, input);
    if (!result.ok) {
      this.fieldErrors = { ...this.fieldErrors, [schema.key]: t(result.error, { min: schema.min ?? 0, max: schema.max ?? 0 }) };
      return;
    }
    const { [schema.key]: _gone, ...rest } = this.fieldErrors;
    void _gone;
    this.fieldErrors = rest;
    const kind = schema.type === 'text' || schema.type === 'textarea' || schema.type === 'number' ? `opt:${w.id}:${schema.key}` : null;
    this.commit(setWidgetOptions(this.doc, page.id, w.id, result.options), kind);
  }

  resetOption(schema: OptionSchema): void {
    const w = this.selected;
    const page = this.page;
    if (!w || !page) return;
    this.undoStack.seal();
    this.commit(setWidgetOptions(this.doc, page.id, w.id, resetField(w.options, schema) as Options));
  }

  // ---- pages ----

  addPageFromTemplate(templateId: string, title: string): void {
    const tpl = findTemplate(templateId);
    const seeds = tpl ? tpl.widgets : [];
    const { doc, pageId } = addPage(this.doc, title.trim() === '' ? t('pages.untitled') : title.trim(), seeds);
    this.undoStack.seal();
    this.commit(doc);
    this.selectPage(pageId);
    this.say(t('pages.added', { name: doc.pages.find((p) => p.id === pageId)?.title ?? '' }));
  }

  rename(pageId: string, title: string): void {
    this.commit(renamePage(this.doc, pageId, title), `rename:${pageId}`);
  }

  moveTo(pageId: string, index: number): void {
    const next = movePage(this.doc, pageId, index);
    this.undoStack.seal();
    if (this.commit(next)) this.say(t('pages.moved', { name: findPage(next, pageId)?.title ?? '', n: index + 1 }));
  }

  setHidden(pageId: string, hidden: boolean): void {
    this.undoStack.seal();
    this.commit(setPageHidden(this.doc, pageId, hidden));
    this.say(t(hidden ? 'pages.hiddenNow' : 'pages.shownNow', { name: findPage(this.doc, pageId)?.title ?? '' }));
  }

  removePage(pageId: string): void {
    const page = findPage(this.doc, pageId);
    if (!page) return;
    this.undoStack.seal();
    this.commit(deletePage(this.doc, pageId));
    this.flash(t('pages.deleted', { name: page.title }), true);
  }

  // ---- undo, redo, history ----

  undo(): void {
    const prev = this.undoStack.undo();
    if (prev) {
      this.apply(prev);
      this.say(t('history.undone'));
    }
  }

  redo(): void {
    const next = this.undoStack.redo();
    if (next) {
      this.apply(next);
      this.say(t('history.redone'));
    }
  }

  /** Undo from the notice bar after a delete. */
  undoFromNotice(): void {
    this.notice = null;
    this.undo();
  }

  restore(version: Version): void {
    const doc = parseLayout(version.layout);
    this.undoStack.seal();
    if (this.commit(doc)) this.say(t('history.restored'));
  }

  // ---- saving ----

  async retrySave(): Promise<void> {
    await this.sync?.flush();
  }

  /** Waits for pending writes. Used before leaving the page and by tests. */
  async flush(): Promise<void> {
    await this.sync?.flush();
  }

  async keepMine(): Promise<void> {
    await this.sync?.keepMine();
  }

  useTheirs(): void {
    const taken = this.sync?.takeTheirs();
    if (!taken) return;
    const doc = parseLayout(taken.data);
    this.undoStack.seal();
    if (this.undoStack.commit(doc, null, docsEqual)) this.apply(doc, false);
    this.say(t('conflict.tookTheirs'));
  }
}
