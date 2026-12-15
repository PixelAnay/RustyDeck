<script lang="ts">
  import { agent } from '../agent.svelte';
  import type { TopicView } from '../hub';
  import { t } from '../i18n';
  import { WELCOME_HASH } from '../router';
  import { NEXT_TEXT, USB_TOPIC, checklist, parseUsbDevices, type UsbDevice } from '../usb';

  // The phones on USB, from the same `devices.usb` topic the setup guide uses. Watching starts when the page
  // opens and stops when it closes, so the agent only looks for phones while someone can see them.
  let view = $state<TopicView>({ status: 'connecting', data: undefined, gone: null });

  $effect(() => {
    return agent.hub.watch(USB_TOPIC, (v) => {
      view = v;
    });
  });

  const phones = $derived(parseUsbDevices(view.data));

  function label(phone: UsbDevice): string {
    return phone.model ?? t('usbs.unnamed', { serial: phone.serial });
  }

  function status(phone: UsbDevice): string {
    const next = checklist([phone]).next;
    if (next.kind === 'done') return t('usbs.linked');
    return t(NEXT_TEXT[next.kind], { state: next.kind === 'replug' ? next.state : '' });
  }
</script>

<section class="usb" aria-labelledby="usb-title">
  <header>
    <h2 id="usb-title">{t('usbs.title')}</h2>
    <p class="muted">{t('usbs.lead')}</p>
  </header>

  {#if view.gone !== null}
    <p class="problem" role="alert">{t('welcome.hub.gone', { reason: view.gone })}</p>
  {:else if view.data === undefined}
    <p class="muted" role="status">{t('usbs.loading')}</p>
  {:else if phones.length === 0}
    <p class="muted">{t('usbs.empty')}</p>
  {:else}
    <ul>
      {#each phones as phone (phone.serial)}
        <li>
          <span class="name">{label(phone)}</span>
          <span class="muted">{status(phone)}</span>
        </li>
      {/each}
    </ul>
  {/if}
  {#if view.status === 'reconnecting'}
    <p class="problem" role="alert">{t('welcome.hub.lost')}</p>
  {/if}

  <p><a class="btn guide" href={WELCOME_HASH}>{t('devices.setup')}</a></p>
</section>

<style>
  .usb {
    display: grid;
    gap: var(--space-4);
    padding-top: var(--space-6);
    border-top: var(--line);
  }
  header {
    display: grid;
    gap: var(--space-2);
  }
  .muted {
    color: var(--text-muted);
  }
  .problem {
    color: var(--crit);
    font-weight: 500;
  }
  ul {
    display: grid;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3) 0;
    border-top: var(--line-soft);
  }
  .name {
    font-weight: 600;
  }
  a.guide {
    text-decoration: none;
    color: var(--text);
  }
</style>
