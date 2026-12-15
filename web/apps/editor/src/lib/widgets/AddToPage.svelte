<script lang="ts">
  import type { EditorState } from '../editor.svelte';
  import { t, type MessageKey } from '../i18n';
  import type { Manifest } from '../catalog';

  let { ed, m, onretry }: { ed: EditorState; m: Manifest; onretry: () => void } = $props();

  let chosen = $state<string | null>(null);
  let result = $state<{ ok: boolean; text: string } | null>(null);

  const pageId = $derived(chosen !== null && ed.doc.pages.some((p) => p.id === chosen) ? chosen : (ed.doc.pages[0]?.id ?? null));

  $effect(() => {
    void m.type;
    result = null;
  });

  const SAVE: Record<string, MessageKey> = {
    saved: 'save.saved',
    pending: 'save.pending',
    saving: 'save.saving',
    error: 'save.error',
    conflict: 'save.conflict'
  };

  function add(): void {
    const page = ed.doc.pages.find((p) => p.id === pageId);
    if (!page) return;
    ed.selectPage(page.id);
    const ok = ed.addWidgetOfType(m.type);
    result = ok
      ? { ok, text: t('wd.add.done', { name: t(m.name), page: page.title }) }
      : { ok, text: t('wd.add.full', { page: page.title }) };
  }
</script>

<section class="add" aria-labelledby="wd-add-title">
  <h2 id="wd-add-title">{t('wd.add.title')}</h2>

  {#if ed.load === 'loading'}
    <p class="hint" role="status">{t('wd.add.loading')}</p>
  {:else if ed.load === 'error'}
    <p class="msg-err" role="alert">{t('wd.add.error')}</p>
    <div class="row"><button type="button" class="btn" onclick={onretry}>{t('state.retry')}</button></div>
  {:else if ed.doc.pages.length === 0}
    <p class="hint">{t('wd.add.noPages')}</p>
    <div class="row"><a class="btn" href="#/layout">{t('wd.add.goLayout')}</a></div>
  {:else}
    <div class="row">
      <label class="field">
        <span>{t('wd.add.page')}</span>
        <select class="input" value={pageId} onchange={(e) => (chosen = e.currentTarget.value)}>
          {#each ed.doc.pages as p (p.id)}
            <option value={p.id}>{p.hidden ? `${p.title} (${t('wd.add.hidden')})` : p.title}</option>
          {/each}
        </select>
      </label>
      <button type="button" class="btn btn-primary" onclick={add}>{t('wd.add.button')}</button>
    </div>
    {#if result}
      <p class={result.ok ? 'msg-ok' : 'msg-err'} role="status">
        {result.text}
        {#if result.ok}
          {t(SAVE[ed.save] ?? 'save.saved')}.
          <a href="#/layout">{t('wd.add.goLayout')}</a>
        {/if}
      </p>
    {/if}
  {/if}
</section>

<style>
  .add {
    display: grid;
    gap: var(--space-4);
  }
  .row {
    align-items: flex-end;
  }
  .field {
    min-width: 14rem;
  }
  .field select {
    width: 100%;
  }
  a.btn {
    text-decoration: none;
  }
</style>
