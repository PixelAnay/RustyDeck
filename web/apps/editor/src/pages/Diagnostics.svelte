<script lang="ts">
  import Page from '../lib/Page.svelte';
  import { agent } from '../lib/agent.svelte';
  import { t } from '../lib/i18n';
    import { CAPS_TOPIC, badgeFor, capName, explainText, parseCaps, widgetsAffected, type Capability } from '../lib/capabilities';
    import { manifestOf } from '../lib/catalog';

  let caps = $state<Capability[] | null>(null);
  // The agent publishes what this computer can do on the caps topic. Nothing is polled.
  $effect(() => {
    if (agent.status !== 'ready') return;
    return agent.hub.watch(CAPS_TOPIC, (view) => {
      caps = parseCaps(view.data);
    });
  });
  const affected = $derived(caps ? widgetsAffected(caps) : []);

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

  {#if agent.status === 'ready'}
    <section class="group wide" aria-labelledby="caps-title">
      <h2 id="caps-title">{t('cap.title')}</h2>
      <p class="hint">{t('cap.lead')}</p>
      {#if !caps}
        <p class="hint" role="status">{t('auto.loading')}</p>
      {:else}
        <ul class="items">
          {#each caps as cap (cap.id)}
            {@const badge = badgeFor(cap)}
            <li>
              <div class="main">
                <strong>{capName(cap.id)}</strong>
                <span class="hint">{explainText(cap)}</span>
              </div>
              <span class="badge {badge.tone}">{t(badge.label)}</span>
            </li>
          {/each}
        </ul>
        {#if affected.length > 0}
          <div class="stack">
            <h3>{t('cap.affected')}</h3>
            <ul class="items">
              {#each affected as a (a.type + a.capability)}
                <li>
                  <span>{manifestOf(a.type) ? t(manifestOf(a.type)!.name) : a.type}</span>
                  <span class="hint">{a.reason ?? capName(a.capability)}</span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}
      {/if}
    </section>
  {/if}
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
