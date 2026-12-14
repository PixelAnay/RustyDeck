<script lang="ts">
  // Cards for the open approval requests. Used by the Approvals widget and by the shell overlay, so a request shows up on any page.
  import type { ApprovalRequest, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { ANSWER, ANSWER_HIGH, deadline, isHigh, secondsLeft } from './approvals';
  import HoldButton from './HoldButton.svelte';

  let { ctx, items, limit = 3 }: {
    ctx: WidgetContext<any>; // eslint-disable-line @typescript-eslint/no-explicit-any -- the option type belongs to the host
    items: ApprovalRequest[];
    limit?: number;
  } = $props();

  let now = $state(Date.now());
  let failed = $state('');
  let answered = $state<Record<string, 'allow' | 'deny'>>({});
  // Plain map on purpose: it records when a request first arrived and is not read reactively.
  const firstSeen = new Map<string, number>();
  const seen = (id: string): number => {
    let t = firstSeen.get(id);
    if (t === undefined) firstSeen.set(id, (t = Date.now()));
    return t;
  };
  const cards = $derived(items.map((a) => ({ a, due: deadline(a, seen(a.id)) })));
  const expired = (due: number | null): boolean => due !== null && due <= now;
  const open = $derived(cards.filter((c) => !answered[c.a.id] && !expired(c.due)));
  const shown = $derived(cards.slice(0, Math.max(1, limit)));

  // The clock runs only while a request with an expiry is open, and stops when none is left.
  const counting = $derived(open.some((c) => c.due !== null));
  $effect(() => {
    if (!counting) return;
    now = Date.now();
    const id = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(id);
  });
  $effect(() => ctx.attention(open.length > 0));
  // Forget requests the agent dropped, so the maps do not grow over a long session.
  $effect(() => {
    const ids = new Set(items.map((i) => i.id));
    for (const id of [...firstSeen.keys()]) if (!ids.has(id)) firstSeen.delete(id);
    for (const id of Object.keys(answered)) if (!ids.has(id)) delete answered[id];
  });

  async function answer(id: string, decision: 'allow' | 'deny'): Promise<void> {
    failed = '';
    answered[id] = decision;
    const r = await ctx.act(ANSWER, { id, decision });
    if (!r.ok) {
      delete answered[id];
      failed = ctx.t('widget.approvals.failed', { message: r.error?.message ?? '' });
    }
  }
  const title = (a: ApprovalRequest): string => a.title ?? a.tool ?? ctx.t('widget.approvals.someone');
  const origin = (a: ApprovalRequest): string => [a.plugin, a.tool && a.tool !== a.title ? a.tool : ''].filter(Boolean).join(': ');
</script>

<ul class="rows">
  {#each shown as { a, due } (a.id)}
    {@const done = answered[a.id]}
    {@const over = expired(due)}
    {@const left = secondsLeft(due, now)}
    <li class="card" data-risk={isHigh(a) ? 'high' : 'normal'} data-state={done ? 'answered' : over ? 'expired' : 'open'}>
      <div class="row">
        <span class="name grow">{title(a)}</span>
        {#if isHigh(a)}<span class="chip" data-on="true">{ctx.t('widget.approvals.high')}</span>{/if}
      </div>
      {#if origin(a)}<div class="sub">{origin(a)}</div>{/if}
      {#if a.detail}<div class="detail">{a.detail}</div>{/if}
      {#if done}
        <div class="meta" role="status">{ctx.t(done === 'allow' ? 'widget.approvals.allowed' : 'widget.approvals.denied')}</div>
      {:else if over}
        <div class="meta" role="status">{ctx.t('widget.approvals.expired')}</div>
      {:else}
        <div class="row">
          <button class="btn grow" type="button" onclick={() => answer(a.id, 'deny')}>{ctx.t('widget.approvals.deny')}</button>
          {#if isHigh(a)}
            <HoldButton {ctx} action={ANSWER_HIGH} args={{ id: a.id, decision: 'allow' }} label={ctx.t('widget.approvals.holdAllow')} holdLabel={ctx.t('widget.approvals.holding')} ondone={() => (answered[a.id] = 'allow')} onfail={(m) => (failed = ctx.t('widget.approvals.failed', { message: m }))} />
          {:else}
            <button class="btn primary grow" type="button" onclick={() => answer(a.id, 'allow')}>{ctx.t('widget.approvals.allow')}</button>
          {/if}
        </div>
        {#if left !== null}<div class="meta">{ctx.t('widget.approvals.autoDeny', { time: ctx.fmt.duration(left) })}</div>{/if}
      {/if}
    </li>
  {/each}
</ul>
{#if items.length > shown.length}<div class="more">{ctx.t('widget.approvals.more', { n: items.length - shown.length })}</div>{/if}
{#if failed}<div class="fail" role="status">{failed}</div>{/if}

<style>
  .card { display: flex; flex-direction: column; gap: var(--space-3); padding: var(--space-3); border: 1px solid var(--border); border-radius: var(--radius-control); min-width: 0; }
  .card[data-risk='high'] { border-color: var(--crit); }
  .card[data-state='expired'], .card[data-state='answered'] { opacity: 0.7; }
  .detail { font-size: var(--fs-label); overflow-wrap: anywhere; max-height: 4.5em; overflow: hidden; }
</style>
