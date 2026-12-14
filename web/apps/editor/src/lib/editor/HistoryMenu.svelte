<script lang="ts">
  import type { EditorState } from '../editor.svelte';
  import { t } from '../i18n';
  import { parseLayout } from '../layout';

  let { ed }: { ed: EditorState } = $props();
  let open = $state(false);

  function summary(layout: Record<string, unknown>): string {
    const doc = parseLayout(layout);
    return t('history.summary', { pages: doc.pages.length, widgets: doc.pages.reduce((n, p) => n + p.widgets.length, 0) });
  }

  function time(at: number): string {
    return new Date(at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
  }
</script>

<svelte:window onkeydown={(e) => { if (open && e.key === 'Escape') open = false; }} />

<details class="history" bind:open>
  <summary class="btn">{t('history.title')}</summary>
  <div class="panel">
    <h2>{t('history.heading')}</h2>
    {#if ed.versions.length === 0}
      <p class="muted">{t('history.empty')}</p>
    {:else}
      <ol>
        {#each ed.versions as v, i (v.at)}
          <li>
            <div class="grow">
              <p class="when">{time(v.at)}{#if i === 0}<span class="tag">{t('history.newest')}</span>{/if}</p>
              <p class="muted">{summary(v.layout)}</p>
            </div>
            <button
              type="button"
              class="btn small"
              disabled={i === 0}
              aria-label={t('history.restoreAt', { time: time(v.at) })}
              onclick={() => { ed.restore(v); open = false; }}>{t('history.restore')}</button
            >
          </li>
        {/each}
      </ol>
      <p class="muted">{t('history.note')}</p>
    {/if}
  </div>
</details>

<style>
  .history {
    position: relative;
  }
  summary {
    list-style: none;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  .panel {
    position: absolute;
    inset-inline-end: 0;
    z-index: 20;
    display: grid;
    gap: var(--space-3);
    width: min(24rem, 90vw);
    margin-top: var(--space-2);
    padding: var(--space-5);
    background: var(--surface-raised);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-card);
    box-shadow: var(--shadow);
  }
  ol {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
    max-height: 18rem;
    overflow: auto;
    border-top: 1px solid var(--border);
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) 0;
    border-bottom: 1px solid var(--border);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .muted {
    color: var(--text-muted);
    font-size: 0.8125rem;
  }
  .tag {
    margin-inline-start: var(--space-3);
    padding: 0 var(--space-3);
    font-size: 0.75rem;
    color: var(--text-muted);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-chip);
  }
  .btn.small {
    padding: 0 var(--space-4);
  }
</style>
