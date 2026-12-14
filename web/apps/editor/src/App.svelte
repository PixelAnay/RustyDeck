<script lang="ts">
  import { agent } from './lib/agent.svelte';
  import { t, type MessageKey } from './lib/i18n';
  import { WELCOME_HASH, hrefFor, isDefaultHash, labelFor, resolveHash, routes } from './lib/router';
  import Empty from './lib/Empty.svelte';
  import Layout from './pages/Layout.svelte';
  import Widgets from './pages/Widgets.svelte';
  import Devices from './pages/Devices.svelte';
  import Automation from './pages/Automation.svelte';
  import Plugins from './pages/Plugins.svelte';
  import Settings from './pages/Settings.svelte';
  import Diagnostics from './pages/Diagnostics.svelte';
  import Welcome from './pages/Welcome.svelte';

  let hash = $state(window.location.hash);
  const resolved = $derived(resolveHash(hash));
  const currentId = $derived(resolved.kind === 'route' ? resolved.route.id : null);

  const statusKey = $derived<MessageKey>(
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
  const statusTone = $derived(
    agent.status === 'ready' ? (agent.demo ? 'warn' : 'ok') : agent.status === 'loading' ? 'muted' : 'crit'
  );

  // Settings and Diagnostics work without an agent, so the theme can be changed and the failure inspected.
  const showBoot = $derived(
    agent.status !== 'ready' && !(resolved.kind === 'route' && (resolved.route.id === 'settings' || resolved.route.id === 'diagnostics'))
  );

  let main: HTMLElement | undefined = $state();

  // First run: a fresh install opens the setup guide once. A link to a specific page is never overridden.
  let offered = false;
  $effect(() => {
    if (!offered && agent.status === 'ready' && agent.onboarded === false && isDefaultHash(hash)) {
      offered = true;
      window.location.hash = WELCOME_HASH;
    }
  });

  function onHashChange(): void {
    hash = window.location.hash;
    // Move focus to the new page heading so keyboard and screen reader users land on it.
    queueMicrotask(() => document.getElementById('page-title')?.focus());
  }

  $effect(() => {
    document.title =
      resolved.kind === 'route'
        ? `${labelFor(resolved.route)} | ${t('app.name')} ${t('app.editor')}`
        : `${t('notfound.title')} | ${t('app.name')}`;
  });

  void agent.boot();
</script>

<svelte:window onhashchange={onHashChange} />

<a class="skip" href="#main-content" onclick={(e) => { e.preventDefault(); main?.focus(); }}>{t('app.skip')}</a>

<header class="top">
  <p class="brand">{t('app.name')}</p>
  <nav aria-label={t('nav.label')}>
    <ul>
      {#each routes as route (route.id)}
        <li>
          <a
            href={hrefFor(route)}
            class:current={currentId === route.id}
            aria-current={currentId === route.id ? 'page' : undefined}>{labelFor(route)}</a
          >
        </li>
      {/each}
    </ul>
  </nav>
  <p class="agent {statusTone}" role="status">{t(statusKey)}</p>
</header>

{#if agent.demo}
  <div class="demo">
    <p>{t('demo.banner')}</p>
    <button type="button" class="btn" onclick={() => agent.reconnect()}>{t('demo.exit')}</button>
  </div>
{/if}

<main id="main-content" tabindex="-1" bind:this={main}>
  {#if showBoot && agent.status === 'loading'}
    <div class="center" role="status">
      <h1>{t('boot.loading.title')}</h1>
      <p class="muted">{t('boot.loading.body')}</p>
    </div>
  {:else if showBoot && agent.status === 'unavailable'}
    <div class="center">
      <Empty top title={t('boot.unavailable.title')} body={t('boot.unavailable.body')}>
        {#if agent.reason}<p class="detail mono">{t('boot.unavailable.detail', { reason: agent.reason })}</p>{/if}
        <div class="actions">
          <button type="button" class="btn btn-primary" onclick={() => agent.boot()}>{t('boot.retry')}</button>
          <button type="button" class="btn" onclick={() => agent.useDemo()}>{t('boot.demo')}</button>
        </div>
      </Empty>
    </div>
  {:else if showBoot && agent.status === 'unauthorized'}
    <div class="center">
      <Empty top title={t('boot.unauthorized.title')} body={t('boot.unauthorized.body')}>
        <div class="actions">
          <button type="button" class="btn btn-primary" onclick={() => agent.boot()}>{t('boot.retry')}</button>
          <button type="button" class="btn" onclick={() => agent.useDemo()}>{t('boot.demo')}</button>
        </div>
      </Empty>
    </div>
  {:else if resolved.kind === 'not-found'}
    <div class="center">
      <Empty top title={t('notfound.title')} body={t('notfound.body', { path: resolved.path })}>
        <a class="btn btn-primary" href={hrefFor(routes[0]!)}>{t('notfound.back')}</a>
      </Empty>
    </div>
  {:else if resolved.route.id === 'layout'}
    <Layout />
  {:else if resolved.route.id === 'widgets'}
    <Widgets />
  {:else if resolved.route.id === 'devices'}
    <Devices />
  {:else if resolved.route.id === 'automation'}
    <Automation />
  {:else if resolved.route.id === 'plugins'}
    <Plugins />
  {:else if resolved.route.id === 'welcome'}
    <Welcome />
  {:else if resolved.route.id === 'settings'}
    <Settings />
  {:else}
    <Diagnostics />
  {/if}
</main>

<style>
  .skip {
    position: absolute;
    inset-inline-start: var(--space-3);
    top: -100px;
    z-index: 10;
    padding: var(--space-3) var(--space-5);
    background: var(--surface-raised);
    color: var(--text);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
  }
  .skip:focus {
    top: var(--space-3);
  }

  .top {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: center;
    column-gap: var(--space-6);
    padding: 0 var(--space-6);
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .brand {
    margin: 0;
    font-weight: 600;
    font-size: 1rem;
  }
  nav {
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: thin;
  }
  ul {
    display: flex;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  nav a {
    position: relative;
    display: flex;
    align-items: center;
    min-height: 56px;
    padding: 0 var(--space-4);
    color: var(--text-muted);
    text-decoration: none;
    white-space: nowrap;
  }
  nav a:hover {
    color: var(--text);
    background: var(--bg);
  }
  nav a:active {
    background: var(--border);
  }
  /* Scale line motif: a tick under each section, longer and in the accent for the current one. */
  nav a::after {
    content: '';
    position: absolute;
    inset-inline: var(--space-4);
    bottom: 0;
    height: 6px;
    background: linear-gradient(var(--border-strong), var(--border-strong)) center bottom / 1px 6px no-repeat;
  }
  nav a.current {
    color: var(--text);
    font-weight: 600;
  }
  nav a.current::after {
    background: linear-gradient(var(--accent), var(--accent)) center bottom / 2px 12px no-repeat;
    height: 12px;
  }

  .agent {
    margin: 0;
    font-size: 0.8125rem;
    font-weight: 500;
    white-space: nowrap;
  }
  .agent.ok {
    color: var(--ok);
  }
  .agent.warn {
    color: var(--warn);
  }
  .agent.crit {
    color: var(--crit);
  }
  .agent.muted {
    color: var(--text-muted);
  }

  .demo {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-6);
    background: var(--surface-raised);
    border-bottom: 1px solid var(--warn);
  }
  .demo p {
    margin: 0;
  }

  main {
    padding: var(--space-7) var(--space-6) var(--space-8);
  }
  main:focus {
    outline: none;
  }
  .center {
    display: grid;
    gap: var(--space-3);
    max-width: 40rem;
    margin-inline: auto;
    padding-top: var(--space-7);
  }
  .muted {
    color: var(--text-muted);
  }
  .detail {
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }
  a.btn {
    text-decoration: none;
    color: var(--accent-contrast);
  }

  /* Under 900 px the brand and status share the first row, the sections scroll in the second. */
  @media (max-width: 900px) {
    .top {
      grid-template-columns: 1fr auto;
      padding: 0 var(--space-4);
    }
    nav {
      grid-column: 1 / -1;
      grid-row: 2;
    }
    .brand,
    .agent {
      padding: var(--space-4) 0;
    }
    main {
      padding: var(--space-6) var(--space-4) var(--space-8);
    }
  }
</style>

