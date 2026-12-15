<script lang="ts">
  // Everything that floats above the pages and listens to the agent: toasts, the page switch card, approval cards, and phone care.
  // It is one lazy chunk (App.svelte imports it after the first paint) and it is not used in the editor preview.
  import { onMount } from 'svelte';
  import { applyTheme } from '@rustydeck/ui';
  import type { ApprovalRequest, Approvals } from '@rustydeck/sdk';
  import type { Session } from '../store/session';
  import type { PanelDeps } from '../widgets/context';
  import { loadExtMessages } from '../widgets/ext-messages';
  import { useStore } from '../widgets/use.svelte';
  import { startLive } from './live';
  import { createPageCard, createToasts } from './overlays';
  import { parseCare, phoneOf } from './phone';
  import PageCard from './PageCard.svelte';
  import Toasts from './Toasts.svelte';

  let { session, deps, goto, pageTitle }: { session: Session; deps: PanelDeps; goto: (spec: string) => void; pageTitle: (spec: string) => string } = $props();
  const t = deps.i18n.t;

  const phone = phoneOf(deps.bridge);
  const toasts = createToasts();
  const toastList = useStore(toasts.items);
  const pageCard = createPageCard((page) => goto(page));
  const card = useStore(pageCard.card);

  const approvals = useStore(session.topic<Approvals>('approvals'));
  const pending = $derived<ApprovalRequest[]>(
    (approvals.value.status === 'live' || approvals.value.status === 'stale') && Array.isArray(approvals.value.value?.pending) ? approvals.value.value.pending : []
  );
  let Cards = $state.raw<typeof import('./ApprovalOverlay.svelte').default | null>(null);
  $effect(() => {
    if (pending.length === 0 || Cards) return;
    void Promise.all([import('./ApprovalOverlay.svelte'), loadExtMessages(deps.i18n)]).then(([m]) => (Cards = m.default));
  });

  // Black theme while phone care asks for it, then back to the theme the panel started with.
  const baseTheme = document.documentElement.getAttribute('data-theme');
  function applyCare(black: boolean): void {
    // The appearance controller keeps the owner's theme and goes back to it, so a theme change while it is night is not lost.
    if (deps.appearance) {
      deps.appearance.setCareBlack(black);
      return;
    }
    if (black) applyTheme('black');
    else if (baseTheme === 'graphite' || baseTheme === 'paper' || baseTheme === 'black') applyTheme(baseTheme);
  }

  onMount(() => {
    const live = startLive(session, phone, { toast: (n) => toasts.push(n), page: (page, seconds) => pageCard.start(page, seconds), refresh: () => session.resyncAll() }, t('notify.untitled'));
    const care = phone.careState();
    if (care) applyCare(care.black);
    const previous = window.rustydeck ?? {};
    const mine = {
      onCare: (state: unknown): void => {
        const c = parseCare(state);
        if (c) applyCare(c.black);
        live.refreshLock();
      },
      onBatteryCare: (): void => void toasts.push({ title: t('notify.batteryCare'), text: '', kind: 'info', seconds: 15, wake: false, page: null, sound: null, vibrate: null })
    };
    window.rustydeck = { ...previous, ...mine } as typeof window.rustydeck;
    return () => {
      live.stop();
      toasts.clear();
      pageCard.stay();
      const cur = window.rustydeck;
      if (cur && cur.onCare === mine.onCare) window.rustydeck = { ...cur, onCare: undefined, onBatteryCare: undefined };
    };
  });
</script>

<Toasts items={toastList.value} closeLabel={t('common.close')} openLabel={t('shell.toastOpen')} ondismiss={toasts.dismiss} onopen={(page, id) => { toasts.dismiss(id); goto(page); }} />
{#if card.value}
  <PageCard text={t('shell.pageCard', { page: pageTitle(card.value.page), n: card.value.secondsLeft })} stayLabel={t('shell.pageStay')} goLabel={t('shell.pageGo')} onstay={pageCard.stay} onnow={pageCard.now} />
{/if}
{#if Cards && pending.length > 0}<Cards {deps} items={pending} />{/if}

