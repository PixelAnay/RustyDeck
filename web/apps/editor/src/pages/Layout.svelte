<script lang="ts">
  import { tick } from 'svelte';
  import Empty from '../lib/Empty.svelte';
  import { agent } from '../lib/agent.svelte';
  import { EditorState } from '../lib/editor.svelte';
  import Canvas from '../lib/editor/Canvas.svelte';
  import Catalog from '../lib/editor/Catalog.svelte';
  import HistoryMenu from '../lib/editor/HistoryMenu.svelte';
  import Inspector from '../lib/editor/Inspector.svelte';
  import PagesList from '../lib/editor/PagesList.svelte';
  import WidgetList from '../lib/editor/WidgetList.svelte';
  import { useCaps } from '../lib/caps-store.svelte';
  import { t, type MessageKey } from '../lib/i18n';
  import type { PreviewStatus } from '../lib/preview';
  import { templates } from '../lib/templates';

  useCaps();

  let ed = $state.raw<EditorState | null>(null);
  let preview = $state(true);
  let previewStatus = $state<PreviewStatus>('off');

  function storage(): Storage | null {
    try {
      return window.localStorage;
    } catch {
      return null;
    }
  }

  $effect(() => {
    // A new editor state per data source (live agent or demo).
    const next = new EditorState(agent.api, storage(), 300, agent.demo ? 'demo' : 'live');
    ed = next;
    void next.init();
    return () => {
      void next.flush();
      next.dispose();
    };
  });

  // The demo agent has no panel to embed, so the preview starts off there and stays the user's choice.
  $effect(() => {
    preview = !agent.demo;
  });

  const STATUS: Record<string, MessageKey> = {
    saved: 'save.saved',
    pending: 'save.pending',
    saving: 'save.saving',
    error: 'save.error',
    conflict: 'save.conflict'
  };

  function isTextEntry(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    if (target.isContentEditable || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT') return true;
    if (target.tagName !== 'INPUT') return false;
    const type = (target as HTMLInputElement).type;
    return !['checkbox', 'radio', 'button', 'submit', 'range'].includes(type);
  }

  function onKey(e: KeyboardEvent): void {
    if (!ed || ed.load !== 'ready') return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if (mod && k === 'z' && !isTextEntry(e.target)) {
      e.preventDefault();
      if (e.shiftKey) ed.redo();
      else ed.undo();
    } else if (mod && k === 'y' && !isTextEntry(e.target)) {
      e.preventDefault();
      ed.redo();
    } else if (e.key === '/' && !mod && !e.altKey && !isTextEntry(e.target)) {
      e.preventDefault();
      document.getElementById('catalog-search')?.focus();
    }
  }

  async function openInspector(): Promise<void> {
    await tick();
    const first = document.querySelector<HTMLElement>('#inspector input, #inspector select, #inspector textarea');
    (first ?? document.getElementById('inspector-title'))?.focus();
  }

  function closeInspector(): void {
    ed?.select(null);
    ed?.requestFocus(null);
  }
</script>

<svelte:window onkeydown={onKey} />

<section class="layout">
  <header class="bar">
    <h1 id="page-title" tabindex="-1">{t('layout.title')}</h1>
    {#if ed && ed.load === 'ready'}
      <div class="tools">
        <p class="save" role="status" data-state={ed.save}>
          {t(STATUS[ed.save] ?? 'save.saved')}
          {#if ed.save === 'error'}<button type="button" class="linkbtn" onclick={() => ed?.retrySave()}>{t('save.retry')}</button>{/if}
        </p>
        <button type="button" class="btn" disabled={!ed.canUndo} aria-keyshortcuts="Control+Z" onclick={() => ed?.undo()}>{t('history.undo')}</button>
        <button type="button" class="btn" disabled={!ed.canRedo} aria-keyshortcuts="Control+Shift+Z" onclick={() => ed?.redo()}>{t('history.redo')}</button>
        <HistoryMenu {ed} />
        <label class="switch">
          <span>{t('preview.toggle')}</span>
          <input type="checkbox" role="switch" bind:checked={preview} />
        </label>
      </div>
    {/if}
  </header>

  {#if !ed || ed.load === 'loading'}
    <p class="status" role="status">{t('layout.loading')}</p>
  {:else if ed.load === 'error'}
    <div class="error" role="alert">
      <p>{t('state.error')}</p>
      <button type="button" class="btn btn-primary" onclick={() => ed?.init()}>{t('state.retry')}</button>
    </div>
  {:else}
    <p class="visually-hidden" role="status" aria-live="polite">{ed.announce}</p>

    {#if ed.save === 'conflict'}
      <div class="alert" role="alert">
        <div>
          <p class="strong">{t('conflict.title')}</p>
          <p class="muted">{t('conflict.body')}</p>
          {#if ed.theirs}<p class="muted">{t('conflict.theirs', { pages: ed.theirs.pages.length, widgets: ed.theirs.pages.reduce((n, p) => n + p.widgets.length, 0) })}</p>{/if}
        </div>
        <div class="actions">
          <button type="button" class="btn btn-primary" onclick={() => ed?.keepMine()}>{t('conflict.keepMine')}</button>
          <button type="button" class="btn" onclick={() => ed?.useTheirs()}>{t('conflict.useTheirs')}</button>
        </div>
      </div>
    {/if}

    {#if ed.notice}
      <div class="notice" role="status">
        <p>{ed.notice.text}</p>
        <div class="actions">
          {#if ed.notice.undo}<button type="button" class="btn" onclick={() => ed?.undoFromNotice()}>{t('history.undo')}</button>{/if}
          <button type="button" class="btn" onclick={() => ed?.dismissNotice()}>{t('notice.dismiss')}</button>
        </div>
      </div>
    {/if}

    {#if ed.doc.pages.length === 0}
      <div class="first">
        <Empty title={t('layout.empty.title')} body={t('layout.empty.body')}>
          <ul class="starters">
            {#each templates as tpl (tpl.id)}
              <li>
                <button type="button" class="btn" onclick={() => ed?.addPageFromTemplate(tpl.id, t(tpl.title))}>
                  {t('layout.empty.start', { name: t(tpl.name) })}
                </button>
                <span class="muted">{t(tpl.description)}</span>
              </li>
            {/each}
          </ul>
        </Empty>
      </div>
    {:else}
      <div class="zones" class:sheet-open={ed.selected !== undefined}>
        <aside class="zone left" aria-label={t('zones.library')}>
          <PagesList {ed} />
          <WidgetList {ed} />
          <Catalog {ed} />
        </aside>
        <div class="zone center">
          <Canvas {ed} {preview} bind:previewStatus onOpenInspector={openInspector} />
        </div>
        <aside class="zone right" aria-label={t('zones.inspector')}>
          <Inspector {ed} onClose={closeInspector} />
        </aside>
      </div>
    {/if}
  {/if}
</section>

<style>
  .layout {
    display: flex;
    flex: 1;
    min-height: 0;
    flex-direction: column;
    gap: var(--space-4);
    width: 100%;
    max-width: 112rem;
    margin-inline: auto;
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    padding-bottom: var(--space-3);
    border-bottom: var(--line-soft);
  }
  h1:focus {
    outline: none;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .save {
    margin-inline-end: var(--space-3);
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .save[data-state='error'],
  .save[data-state='conflict'] {
    color: var(--crit);
  }
  .linkbtn {
    padding: 0 var(--space-2);
    font: inherit;
    color: var(--text);
    background: transparent;
    border: 0;
    text-decoration: underline;
  }
  .switch {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 44px;
    margin-inline-start: var(--space-3);
    color: var(--text-muted);
  }

  .status {
    color: var(--text-muted);
  }
  .error {
    display: grid;
    gap: var(--space-4);
    justify-items: start;
    padding: var(--space-4) var(--space-5);
    border: var(--line);
    border-color: var(--crit);
  }
  .error p {
    color: var(--crit);
  }
  .alert,
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3) var(--space-4);
    padding: var(--space-3) var(--space-4);
    border: var(--line);
    border-color: var(--warn);
  }
  .notice {
    border-color: var(--border-strong);
  }
  .strong {
    font-weight: 600;
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .first {
    max-width: 44rem;
  }
  .starters {
    display: grid;
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .starters li {
    display: grid;
    gap: var(--space-2);
    justify-items: start;
  }

  /* Three zones separated by dotted rules, no boxes. Each zone scrolls inside itself; the page does not. */
  .zones {
    display: grid;
    flex: 1;
    min-height: 0;
    grid-template-columns: 19rem minmax(0, 1fr) 18.5rem;
    grid-template-rows: minmax(0, 1fr);
  }
  .zone {
    position: relative;
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  .left,
  .right {
    display: grid;
    align-content: start;
    gap: var(--space-6);
  }
  .left {
    padding-inline-end: var(--space-5);
    border-inline-end: var(--line-soft);
  }
  .right {
    padding-inline-start: var(--space-5);
    border-inline-start: var(--line-soft);
  }
  .center {
    display: grid;
    padding-inline: var(--space-5);
  }

  /* Under 900 px the canvas leads, the library follows, and the inspector becomes a bottom sheet (DESIGN.md 8.2). */
  @media (max-width: 899px) {
    .layout {
      flex: none;
    }
    .zones {
      display: grid;
      flex: none;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: none;
      gap: var(--space-5);
    }
    .zone {
      overflow: visible;
    }
    .center {
      order: -1;
      padding-inline: 0;
    }
    .left {
      padding-inline-end: 0;
      border-inline-end: 0;
    }
    .right {
      display: none;
      padding-inline-start: 0;
      border-inline-start: 0;
    }
    .sheet-open .right {
      position: fixed;
      inset-inline: 0;
      bottom: 0;
      z-index: 15;
      display: grid;
      max-height: 60vh;
      overflow-y: auto;
      padding: var(--space-4);
      background: var(--surface-raised);
      border-top: var(--line);
    }
    .sheet-open {
      padding-bottom: 60vh;
    }
    :global(.inspector .close) {
      display: inline-flex;
    }
  }
</style>
