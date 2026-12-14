<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { agent } from '../lib/agent.svelte';
  import { t } from '../lib/i18n';

  let checking = $state(false);

  async function recheck(): Promise<void> {
    checking = true;
    try {
      await agent.boot();
    } finally {
      checking = false;
    }
  }

  const statusKey = $derived(
    agent.status === 'ready'
      ? agent.demo
        ? 'agent.demo'
        : 'agent.live'
      : agent.status === 'loading'
        ? 'agent.checking'
        : agent.status === 'unauthorized'
          ? 'agent.unauthorized'
          : 'agent.unavailable'
  );
  const sourceKey = $derived(
    agent.status !== 'ready'
      ? 'diagnostics.source.none'
      : agent.demo
        ? 'diagnostics.source.demo'
        : 'diagnostics.source.live'
  );
</script>

<Page title={t('diagnostics.title')} lead={t('diagnostics.lead')}>
  <section class="group">
    <h2>{t('diagnostics.connection')}</h2>
    <dl>
      <dt>{t('diagnostics.status')}</dt>
      <dd>{t(statusKey)}</dd>
      <dt>{t('diagnostics.source')}</dt>
      <dd>{t(sourceKey)}</dd>
      <dt>{t('diagnostics.version')}</dt>
      <dd class="mono">{agent.session?.agentVersion ?? t('diagnostics.unknown')}</dd>
    </dl>
    <button type="button" class="btn" disabled={checking} onclick={recheck}>
      {checking ? t('diagnostics.checking') : t('diagnostics.recheck')}
    </button>
  </section>
</Page>

<style>
  .group {
    display: grid;
    gap: var(--space-4);
    justify-items: start;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: var(--space-3) var(--space-6);
    margin: 0;
    padding: var(--space-4) 0;
    border-top: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    align-self: stretch;
  }
  dt {
    color: var(--text-muted);
  }
  dd {
    margin: 0;
  }
</style>
