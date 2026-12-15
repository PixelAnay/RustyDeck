<script lang="ts">
  import { agent } from '../agent.svelte';
  import type { Versioned } from '../api';
  import { SectionSaver } from '../section-saver';
  import { loadAppearance, saveAppearance } from '../automation-api';
  import { reasonOf } from '../devices/errors';
  import { t } from '../i18n';
  import { cleanAppearance, type Appearance, type AppearanceFile, type FontEntry } from '../appearance';
  import AppearanceForm from './AppearanceForm.svelte';

  let { fonts }: { fonts: FontEntry[] } = $props();

  type Level = 'profile' | 'page' | 'widget';
  interface PageInfo {
    id: string;
    title: string;
    widgets: { id: string; type: string }[];
  }

  let file = $state<Versioned<AppearanceFile> | null>(null);
  let pages = $state<PageInfo[]>([]);
  let loadError = $state('');
  let level = $state<Level>('profile');
  let pageId = $state('');
  let widgetId = $state('');
  let status = $state<'saved' | 'pending' | 'saving' | 'error'>('saved');
  let errorText = $state('');
  let timer: ReturnType<typeof setTimeout> | undefined;

  const page = $derived(pages.find((p) => p.id === pageId));
  const scopeKey = $derived(level === 'profile' ? '' : level === 'page' ? pageId : `${pageId}/${widgetId}`);
  const scopeReady = $derived(level === 'profile' || (level === 'page' && pageId !== '') || (level === 'widget' && pageId !== '' && widgetId !== ''));
  const current = $derived<Appearance>(
    !file ? {} : level === 'profile' ? file.data.profile : level === 'page' ? (file.data.pages[pageId] ?? {}) : (file.data.widgets[scopeKey] ?? {})
  );

  async function load(): Promise<void> {
    loadError = '';
    try {
      file = await loadAppearance(agent.api);
    } catch (error) {
      loadError = reasonOf(error);
      return;
    }
    try {
      const layout = await agent.api.getConfig<{ pages?: { id?: unknown; title?: unknown; widgets?: { id?: unknown; type?: unknown }[] }[] }>('layouts/default');
      pages = (layout.data.pages ?? []).flatMap((p) =>
        typeof p.id === 'string'
          ? [{
              id: p.id,
              title: typeof p.title === 'string' ? p.title : p.id,
              widgets: (p.widgets ?? []).flatMap((w) => (typeof w.id === 'string' ? [{ id: w.id, type: typeof w.type === 'string' ? w.type : w.id }] : []))
            }]
          : []
      );
      if (pageId === '' && pages[0]) pageId = pages[0].id;
    } catch {
      pages = [];
    }
  }
  void load();

  function update(next: Appearance): void {
    if (!file || !scopeReady) return;
    const clean = cleanAppearance(next);
    const data: AppearanceFile = { ...file.data, pages: { ...file.data.pages }, widgets: { ...file.data.widgets } };
    if (level === 'profile') data.profile = clean;
    else {
      const target = level === 'page' ? data.pages : data.widgets;
      if (Object.keys(clean).length === 0) delete target[scopeKey];
      else target[scopeKey] = clean;
    }
    file = { ...file, data };
    status = 'pending';
    clearTimeout(timer);
    timer = setTimeout(() => void saver.changed(), 300);
  }

  const saver = new SectionSaver<AppearanceFile>({
    current: () => file,
    replace: (next) => (file = next),
    put: (data, revision) => saveAppearance(agent.api, data, revision),
    reload: load,
    status: (state, text) => {
      status = state;
      errorText = text;
    }
  });

  const levels: readonly { id: Level; label: 'ap.level.profile' | 'ap.level.page' | 'ap.level.widget' }[] = [
    { id: 'profile', label: 'ap.level.profile' },
    { id: 'page', label: 'ap.level.page' },
    { id: 'widget', label: 'ap.level.widget' }
  ];
</script>

<section class="stack" aria-labelledby="ap-title">
  <h2 id="ap-title">{t('ap.title')}</h2>
  <p class="hint">{t('ap.lead')}</p>

  {#if loadError}
    <p class="msg-err" role="alert">{t('auto.err.load', { reason: loadError })} <button type="button" class="btn" onclick={load}>{t('save.retry')}</button></p>
  {:else if !file}
    <p class="hint" role="status">{t('auto.loading')}</p>
  {:else}
    <fieldset class="levels">
      <legend>{t('ap.level')}</legend>
      <div class="row">
        {#each levels as l (l.id)}
          <label class="pick" class:selected={level === l.id}>
            <input type="radio" name="ap-level" value={l.id} checked={level === l.id} onchange={() => (level = l.id)} />
            <span>{t(l.label)}</span>
          </label>
        {/each}
      </div>
    </fieldset>

    {#if level !== 'profile'}
      {#if pages.length === 0}
        <p class="hint">{t('ap.noPages')}</p>
      {:else}
        <div class="row">
          <label class="field">
            <span>{t('ap.page')}</span>
            <select class="input" bind:value={pageId} onchange={() => (widgetId = '')}>
              {#each pages as p (p.id)}<option value={p.id}>{p.title}</option>{/each}
            </select>
          </label>
          {#if level === 'widget'}
            <label class="field">
              <span>{t('ap.widget')}</span>
              <select class="input" bind:value={widgetId}>
                <option value="">{t('sc.f.choose')}</option>
                {#each page?.widgets ?? [] as w (w.id)}<option value={w.id}>{w.id}</option>{/each}
              </select>
            </label>
          {/if}
        </div>
      {/if}
    {/if}

    {#if scopeReady}
      {#key scopeKey + level}
        <AppearanceForm value={current} {fonts} onchange={update} idPrefix="ap-form" />
      {/key}
      {#if status === 'error'}
        <p class="msg-err" role="alert">{errorText} <button type="button" class="btn" onclick={() => saver.changed()}>{t('save.retry')}</button></p>
      {:else}
        <p class="hint" role="status">{status === 'saved' ? t('save.saved') : status === 'pending' ? t('save.pending') : t('save.saving')}</p>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section {
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  h2 {
    margin: 0;
    font-size: 1rem;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
  }
  legend {
    padding: 0;
    margin-bottom: var(--space-3);
    font-weight: 500;
  }
  .pick {
    position: relative;
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0 var(--space-5);
    border: var(--line);
    background: var(--surface);
  }
  .pick:hover {
    background: var(--surface-raised);
  }
  .pick.selected {
    border-color: var(--accent);
    font-weight: 600;
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .pick input {
    position: absolute;
    inset: 0;
    margin: 0;
    opacity: 0;
    cursor: pointer;
  }
  .pick:has(input:focus-visible) {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
</style>
