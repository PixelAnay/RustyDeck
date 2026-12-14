<script lang="ts">
  import { onMount } from 'svelte';
  import { Icon, PageDots, Toast } from '@rustydeck/ui';
  import type { BridgeCallbacks } from '@rustydeck/sdk';
  import type { Orientation } from '@rustydeck/grid';
  import type { Session } from './store/session';
  import { indexOfPage, normalizeLayout } from './store/layout';
  import type { PanelDeps } from './widgets/context';
  import { useStore } from './widgets/use.svelte';
  import PageView from './shell/PageView.svelte';
  import Overview from './shell/Overview.svelte';
  import { createIdleReturn } from './shell/gesture';
  import { createHints } from './shell/hint';
  import type { Access } from './pairing/access';
  import PairingScreen from './pairing/PairingScreen.svelte';
  import RemovedScreen from './pairing/RemovedScreen.svelte';
  import { claimPairing, browserDeviceName } from './pairing/claim';
  import type PhoneScreenType from './pairing/PhoneScreen.svelte';
  import type { PairEvent, PhoneNative } from './pairing/phone';
  import type { NativeBridge } from './transport/android';

  let { session, deps, demo = false, preview = false, access = null, native = null }: { session: Session; deps: PanelDeps; demo?: boolean; preview?: boolean; access?: Access | null; native?: NativeBridge | null } = $props();
  const t = deps.i18n.t;

  const status = useStore(session.status);
  const lastSeen = useStore(session.lastSeen);
  const layoutTopic = useStore(session.topic<unknown>('layout'));
  const layout = $derived(normalizeLayout(layoutTopic.value.value, { keepHidden: preview }));

  const gate = access ? useStore(access.view) : null;
  const gateView = $derived(gate ? gate.value : { state: 'ok' as const });

  const hints = createHints();
  const hint = useStore(hints.current);
  deps.openSetup = () => hints.show(t('frame.setupHint'));

  let index = $state(0);
  let currentId: string | null = null;
  let seeded = false;
  let overview = $state(false);
  // The pairing screen is a separate chunk, fetched the first time it is needed. Old shells without the bridge methods get no controls.
  const canPair = !!native?.pairFromLink;
  let phone = $state(false);
  // A report that arrives while the screen is closed (a link opened from outside the app) opens it with that report.
  // svelte-ignore non_reactive_update
  let pendingPair: PairEvent | null = null;
  let PhoneScreen = $state<typeof PhoneScreenType | null>(null);
  const closePhone = (): void => { phone = false; pendingPair = null; };
  async function showPhone(): Promise<void> {
    overview = false;
    phone = true;
    PhoneScreen ??= (await import('./pairing/PhoneScreen.svelte')).default;
  }
  // No paired PC and no route: go straight to pairing, once. (A USB cable connects without one.)
  $effect(() => {
    // The shell lists paired PCs as JSON text: an empty list is exactly "[]".
    if (canPair && !PhoneScreen && status.value === 'offline' && native?.pcs?.() === '[]') void showPhone();
  });
  let orientation: Orientation = 'landscape';
  const attended = $state(new Set<string>());
  deps.attention = (id, on) => {
    if (on) attended.add(id);
    else attended.delete(id);
  };
  const attention = $derived.by(() => {
    const out: Record<number, number> = {};
    layout?.pages.forEach((p, i) => {
      const n = p.widgets.filter((w) => attended.has(w.id)).length;
      if (n > 0) out[i] = n;
    });
    return out;
  });

  // Keep the user on their page when the layout changes. The first layout opens the home page.
  $effect(() => {
    const l = layout;
    if (!l) return;
    if (!seeded) {
      seeded = true;
      index = l.homeIndex;
    } else {
      index = indexOfPage(l, currentId, index);
    }
    currentId = l.pages[index]?.id ?? null;
  });

  // The page shown before the current one, for the ack target of rules that switch pages for a while.
  let backId: string | null = null;
  function go(i: number): void {
    const l = layout;
    if (!l || l.pages.length === 0) return;
    const was = currentId;
    index = Math.min(l.pages.length - 1, Math.max(0, i));
    currentId = l.pages[index]?.id ?? null;
    if (was !== null && was !== currentId) backId = was;
  }
  /** A page id, or 
ext, prev or ack. An unknown id does nothing. */
  function target(spec: string): number | null {
    const l = layout;
    if (!l || l.pages.length === 0) return null;
    if (spec === 'next') return Math.min(l.pages.length - 1, index + 1);
    if (spec === 'prev') return Math.max(0, index - 1);
    const id = spec === 'back' ? backId : spec;
    const i = id === null ? -1 : l.pages.findIndex((p) => p.id === id);
    return i >= 0 ? i : null;
  }
  function goTo(spec: string): void {
    const i = target(spec);
    if (i === null) return;
    overview = false;
    go(i);
  }
  deps.goto = goTo;

  const idle = createIdleReturn({
    timeoutSec: () => layout?.pages[index]?.idleReturnSec ?? layout?.idleReturnSec ?? 0,
    isHome: () => index === (layout?.homeIndex ?? 0),
    goHome: () => {
      overview = false;
      go(layout?.homeIndex ?? 0);
    }
  });
  $effect(() => {
    // Restart the idle timer when the page changes by any route.
    index;
    idle.poke();
  });

  function key(e: KeyboardEvent): void {
    idle.poke();
    const el = e.target as HTMLElement | null;
    if (overview || (el && /^(INPUT|SELECT|TEXTAREA)$/.test(el.tagName))) return;
    if (e.key === 'ArrowRight') go(index + 1);
    else if (e.key === 'ArrowLeft') go(index - 1);
  }

  // Toasts, page switches, approval cards and phone care are one lazy chunk, so they cost the first paint nothing.
  // The editor preview has none of them.
  let Overlays = $state.raw<typeof import('./shell/Overlays.svelte').default | null>(null);
  const pageTitle = (spec: string): string => {
    const i = target(spec);
    return (i !== null ? layout?.pages[i]?.title : null) ?? spec;
  };
  $effect(() => {
    if (preview || Overlays) return;
    void import('./shell/Overlays.svelte').then((m) => (Overlays = m.default));
  });
  onMount(() => {
    const permanent = session.retain('layout');
    const visibility = (): void => session.setPaused(document.hidden);
    document.addEventListener('visibilitychange', visibility);
    const cb: Partial<BridgeCallbacks> = {
      onLifecycle: (s) => session.setPaused(s === 'paused' || s === 'screen-off'),
      onPair: (s, detail) => {
        if (phone && PhoneScreen) return;
        pendingPair = [s, detail];
        if (!phone) void showPhone();
      },
      onBack: () => {
        if (phone) closePhone();
        else if (overview) overview = false;
        else go(layout?.homeIndex ?? 0);
      }
    };
    window.rustydeck = cb;
    return () => {
      permanent();
      idle.stop();
      document.removeEventListener('visibilitychange', visibility);
      window.rustydeck = undefined;
    };
  });

  const offline = $derived(status.value === 'offline');
  const banner = $derived.by(() => {
    if (status.value === 'offline') return lastSeen.value === null ? t('banner.offlineNever') : t('banner.offlineSince', { time: deps.fmt.time(lastSeen.value) });
    if (status.value === 'connecting' && lastSeen.value === null && !layout) return t('banner.connecting');
    return '';
  });
  const emptyText = $derived.by(() => {
    const s = layoutTopic.value;
    if (s.status === 'error' || (s.status === 'unavailable' && s.reason !== 'needs_setup')) return t('shell.layoutError');
    if (layout && layout.pages.length === 0) return t('shell.noPages');
    if (offline) return t('shell.layoutOffline');
    if (s.status === 'loading') return t('shell.layoutLoading');
    return t('shell.layoutMissing');
  });
</script>

<svelte:window onpointerdowncapture={() => idle.poke()} onkeydown={key} />

{#if gateView.state === 'pair'}
  <PairingScreen {t} reason={gateView.reason} claim={(code) => claimPairing(code, { deviceName: browserDeviceName() })} onpaired={() => access?.paired()} />
{:else if phone && PhoneScreen}
  <PhoneScreen {t} bridge={native as PhoneNative} reason={gateView.state === 'removed' ? 'removed' : 'manual'} initial={pendingPair} onclose={closePhone} onpaired={() => { closePhone(); access?.paired(); }} />
{:else if gateView.state === 'removed'}
  <RemovedScreen {t} pcName={gateView.pcName} onpair={canPair ? showPhone : undefined} />
{:else}
<div class="shell">
  {#if banner}
    <div class="banner" role="status"><Icon name="wifi-slash" size={20} /><span>{banner}</span>{#if canPair}<button class="btn quiet" type="button" onclick={showPhone}>{t('native.banner.manage')}</button>{/if}</div>
  {/if}
  {#if demo}<div class="demo" role="note">{t('banner.demo')}</div>{/if}
  {#if Overlays}<Overlays {session} {deps} goto={goTo} {pageTitle} />{/if}
  {#if hint.value}
    <div class="hint"><Toast kind={hint.value.kind} text={hint.value.text} closeLabel={t('common.close')} onclose={hints.hide} /></div>
  {/if}

  {#if layout && layout.pages.length > 0}
    <PageView {layout} {index} {deps} {offline} onindex={go} onorientation={(o) => (orientation = o)} />
    <PageDots count={layout.pages.length} current={index} {attention} label={t('shell.pages')} onopen={() => (overview = true)} />
    {#if overview}
      <Overview pages={layout.pages} {index} {t} onselect={(i) => { go(i); overview = false; }} onclose={() => (overview = false)} onphone={canPair ? showPhone : undefined} />
    {/if}
  {:else}
    <div class="center" role="status">{emptyText}</div>
  {/if}
</div>
{/if}

<style>
  .shell { height: 100%; display: flex; flex-direction: column; position: relative; overflow: hidden; }
  .banner { display: flex; align-items: center; gap: var(--space-3); margin: var(--edge) var(--edge) 0; padding: var(--space-3) var(--space-4);
    background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-control); font-size: var(--fs-body); }
  .banner :global(.icon) { color: var(--crit); }
  .banner span { flex: 1; }
  .demo { position: absolute; bottom: var(--space-3); inset-inline-start: var(--edge); z-index: 5; padding: var(--space-1) var(--space-3); background: var(--surface-raised); border: 1px solid var(--border); border-radius: 4px; font-size: var(--fs-micro); font-weight: 500; color: var(--text); pointer-events: none; }
  .hint { position: absolute; top: var(--edge); inset-inline: var(--edge); z-index: 20; }
  .center { flex: 1; display: flex; align-items: center; justify-content: center; text-align: center; padding: var(--space-6); color: var(--text-muted); }
</style>


