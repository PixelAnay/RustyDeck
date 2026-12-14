<script lang="ts">
  import { agent } from '../lib/agent.svelte';
  import DeviceRow from '../lib/devices/DeviceRow.svelte';
  import { reasonOf } from '../lib/devices/errors';
  import PairingDialog from '../lib/devices/PairingDialog.svelte';
  import UsbSection from '../lib/devices/UsbSection.svelte';
  import WifiSection from '../lib/devices/WifiSection.svelte';
  import type { TopicView } from '../lib/hub';
  import { t } from '../lib/i18n';
  import Page from '../lib/Page.svelte';
  import {
    PAIRED_TOPIC,
    knownProfiles,
    parseDevices,
    upsertDevice,
    type PairKind,
    type PairedDevice
  } from '../lib/pairing';

  type Load = { kind: 'loading' } | { kind: 'error'; reason: string } | { kind: 'ready' };
  let load = $state<Load>({ kind: 'loading' });
  let devices = $state<PairedDevice[]>([]);
  let live = $state<TopicView['status']>('connecting');
  let now = $state(Date.now());

  // The pairing dialog. `runs` gives every opening a fresh dialog, so a retry never reuses stale state.
  let pairing = $state<PairKind | null>(null);
  let runs = $state(0);
  // Bumped when a pairing starts: it turns Wi-Fi on, so the Wi-Fi section reads the status again.
  let wifiKey = $state(0);

  async function read(): Promise<void> {
    try {
      devices = await agent.api.getDevices();
      load = { kind: 'ready' };
    } catch (error) {
      if (load.kind !== 'ready') load = { kind: 'error', reason: reasonOf(error) };
    }
  }

  // The first read comes from GET /api/devices. After that the hub topic keeps the list current, including the
  // online flag when a phone connects or disconnects.
  $effect(() => {
    void read();
    return agent.hub.watch(PAIRED_TOPIC, (view) => {
      live = view.status;
      const list = parseDevices(view.data);
      if (list !== null) {
        devices = list;
        load = { kind: 'ready' };
      }
    });
  });

  // Ages in the list ("2 min ago") move on without a reload.
  $effect(() => {
    const timer = window.setInterval(() => {
      now = Date.now();
    }, 30_000);
    return () => window.clearInterval(timer);
  });

  function openPairing(kind: PairKind): void {
    runs += 1;
    pairing = kind;
  }

  function closed(): void {
    pairing = null;
    // The claim may have landed between the last poll and the close. The list is the truth.
    void read();
  }

  const profiles = $derived(knownProfiles(devices));
</script>

<Page title={t('devices.title')} lead={t('devices.lead')}>
  <section class="paired" aria-labelledby="paired-title">
    <header>
      <h2 id="paired-title">{t('devices.paired.title')}</h2>
      <div class="pair-actions">
        <button type="button" class="btn btn-primary" onclick={() => openPairing('android')}>{t('devices.pair.phone')}</button>
        <button type="button" class="btn" onclick={() => openPairing('browser')}>{t('devices.pair.browser')}</button>
      </div>
    </header>

    {#if load.kind === 'loading'}
      <p class="muted" role="status">{t('devices.paired.loading')}</p>
    {:else if load.kind === 'error'}
      <div class="notice">
        <p class="problem" role="alert">{t('devices.paired.error', { reason: load.reason })}</p>
        <button type="button" class="btn" onclick={read}>{t('state.retry')}</button>
      </div>
    {:else if devices.length === 0}
      <div class="empty">
        <p class="empty-title">{t('devices.paired.empty.title')}</p>
        <p class="muted">{t('devices.paired.empty.body')}</p>
      </div>
    {:else}
      <ul class="list" aria-label={t('devices.paired.title')}>
        {#each devices as device (device.id)}
          <DeviceRow
            {device}
            api={agent.api}
            {profiles}
            {now}
            onchanged={(next) => (devices = upsertDevice(devices, next))}
            onrevoked={(id) => (devices = devices.filter((d) => d.id !== id))}
          />
        {/each}
      </ul>
    {/if}
    {#if live === 'reconnecting'}
      <p class="problem" role="alert">{t('devices.paired.live.lost')}</p>
    {/if}
  </section>

  <WifiSection api={agent.api} refreshKey={wifiKey} />

  <UsbSection />
</Page>

{#if pairing !== null}
  {#key runs}
    <PairingDialog kind={pairing} api={agent.api} onstarted={() => (wifiKey += 1)} onclosed={closed} />
  {/key}
{/if}

<style>
  .paired {
    display: grid;
    gap: var(--space-4);
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3) var(--space-5);
  }
  .pair-actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  .list {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .muted {
    color: var(--text-muted);
  }
  .problem {
    color: var(--crit);
    font-weight: 500;
  }
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
  }
  .empty {
    display: grid;
    gap: var(--space-2);
    padding: var(--space-5) 0;
    border-top: 1px solid var(--border);
  }
  .empty-title {
    font-weight: 600;
  }
  .empty .muted {
    max-width: 60ch;
  }
</style>
