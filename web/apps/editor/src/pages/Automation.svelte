<script lang="ts">
  import Page from '../lib/Page.svelte';
  import ShortcutsPanel from '../lib/automation/ShortcutsPanel.svelte';
  import RulesPanel from '../lib/automation/RulesPanel.svelte';
  import WebhooksPanel from '../lib/automation/WebhooksPanel.svelte';
  import { t, type MessageKey } from '../lib/i18n';

  type Tab = 'shortcuts' | 'rules' | 'webhooks';
  const tabs: readonly { id: Tab; label: MessageKey }[] = [
    { id: 'shortcuts', label: 'auto.tab.shortcuts' },
    { id: 'rules', label: 'auto.tab.rules' },
    { id: 'webhooks', label: 'auto.tab.webhooks' }
  ];
  let tab = $state<Tab>('shortcuts');

  function onKey(event: KeyboardEvent): void {
    const i = tabs.findIndex((x) => x.id === tab);
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = tabs[(i + step + tabs.length) % tabs.length];
    if (!next) return;
    tab = next.id;
    queueMicrotask(() => document.getElementById(`tab-${next.id}`)?.focus());
  }
</script>

<Page title={t('automation.title')} lead={t('automation.lead')}>
  <div class="tabs" role="tablist" aria-label={t('auto.tabs')} tabindex="-1" onkeydown={onKey}>
    {#each tabs as item (item.id)}
      <button
        type="button"
        role="tab"
        id={`tab-${item.id}`}
        aria-selected={tab === item.id}
        aria-controls={`panel-${item.id}`}
        tabindex={tab === item.id ? 0 : -1}
        onclick={() => (tab = item.id)}>{t(item.label)}</button
      >
    {/each}
  </div>
  <div role="tabpanel" id={`panel-${tab}`} aria-labelledby={`tab-${tab}`}>
    {#if tab === 'shortcuts'}
      <ShortcutsPanel />
    {:else if tab === 'rules'}
      <RulesPanel />
    {:else}
      <WebhooksPanel />
    {/if}
  </div>
</Page>
