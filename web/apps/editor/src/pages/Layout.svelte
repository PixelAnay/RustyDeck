<script lang="ts">
  import Page from '../lib/Page.svelte';
  import Empty from '../lib/Empty.svelte';
  import Planned from '../lib/Planned.svelte';
  import { agent } from '../lib/agent.svelte';
  import { RevisionConflictError, type LayoutFile, type Versioned } from '../lib/api';
  import { t } from '../lib/i18n';

  type Load =
    | { state: 'loading' }
    | { state: 'error'; message: string }
    | { state: 'ready'; file: Versioned<LayoutFile> };

  let load = $state<Load>({ state: 'loading' });
  // Ignore answers from a request that a newer one has replaced (retry, or switching to demo).
  let ticket = 0;

  async function fetchLayout(): Promise<void> {
    const mine = ++ticket;
    load = { state: 'loading' };
    try {
      const file = await agent.api.getConfig<LayoutFile>('layouts/default');
      if (mine === ticket) load = { state: 'ready', file };
    } catch (error) {
      if (mine !== ticket) return;
      const message =
        error instanceof RevisionConflictError ? t('api.conflict') : t('state.error');
      load = { state: 'error', message };
    }
  }

  $effect(() => {
    // Reload when the data source changes (live agent or demo).
    void agent.api;
    void fetchLayout();
  });
</script>

<Page title={t('layout.title')} lead={t('layout.lead')}>
  {#if load.state === 'loading'}
    <p class="status" role="status">{t('layout.loading')}</p>
  {:else if load.state === 'error'}
    <div class="error" role="alert">
      <p>{load.message}</p>
      <button type="button" class="btn btn-primary" onclick={fetchLayout}>{t('state.retry')}</button>
    </div>
  {:else}
    <section class="file">
      <h2>{t('layout.file')}</h2>
      <dl>
        <dt>{t('layout.profile')}</dt>
        <dd class="mono">default</dd>
        <dt>{t('layout.revision')}</dt>
        <dd class="mono">{load.file.revision}</dd>
        <dt>{t('layout.pages')}</dt>
        <dd>{load.file.data.pages.length}</dd>
      </dl>
    </section>
    {#if load.file.data.pages.length === 0}
      <Empty title={t('layout.empty.title')} body={t('layout.empty.body')} pending />
    {/if}
    <Planned
      label={t('layout.planned')}
      items={[
        t('layout.planned.canvas'),
        t('layout.planned.catalog'),
        t('layout.planned.inspector'),
        t('layout.planned.undo')
      ]}
    />
  {/if}
</Page>

<style>
  .status {
    color: var(--text-muted);
  }
  .error {
    display: grid;
    gap: var(--space-4);
    justify-items: start;
    padding: var(--space-5);
    border: 1px solid var(--crit);
    border-radius: var(--radius-card);
    background: var(--surface);
  }
  .error p {
    color: var(--crit);
  }
  .file {
    display: grid;
    gap: var(--space-3);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-3) var(--space-6);
    margin: 0;
    padding: var(--space-4) 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
  }
  dt {
    color: var(--text-muted);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
</style>
