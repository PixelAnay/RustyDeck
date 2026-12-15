<script lang="ts">
  // One list item that opens something on the PC. The phone sends the topic and the item id, never a URL: the agent looks
  // the link up in its own data and opens it (action `link.open`). Without an id the item is shown as plain text.
  import type { Snippet } from 'svelte';
  import type { WidgetContext } from '@rustydeck/sdk';
  import type { LinkTopic } from './integrations';

  let { ctx, topic, id, label, level, children }: {
    ctx: WidgetContext<any>; // eslint-disable-line @typescript-eslint/no-explicit-any -- widgets pass their own option type
    topic: LinkTopic;
    id: string | null | undefined;
    /** Accessible name of the button, for example "Open on the PC: Fix it". */
    label: string;
    level?: string;
    children: Snippet;
  } = $props();

  let phase = $state<'idle' | 'pending' | 'error'>('idle');
  let cause = $state('');
  let gen = 0;

  async function open(): Promise<void> {
    if (phase === 'pending' || !id) return;
    const g = ++gen;
    phase = 'pending';
    cause = '';
    let r;
    try {
      r = await ctx.act('link.open', { topic, id });
    } catch (e) {
      r = { ok: false, error: { code: 'failed', message: e instanceof Error ? e.message : String(e) } };
    }
    if (g !== gen) return;
    if (r.ok) phase = 'idle';
    else {
      cause = r.error?.message ?? '';
      phase = 'error';
    }
  }
</script>

<li class="item" data-level={level}>
  {#if id}
    <button class="row hit" type="button" aria-label={label} aria-busy={phase === 'pending' ? 'true' : undefined} data-phase={phase} onclick={open}>{@render children()}</button>
  {:else}
    <div class="row">{@render children()}</div>
  {/if}
  {#if phase === 'error'}<div class="fail err" role="alert">{ctx.t('widget.link.failed', { cause: cause || ctx.t('widget.link.unknown') })}</div>{/if}
</li>

<style>
  .item { display: flex; flex-direction: column; min-width: 0; }
  .hit { width: 100%; min-height: 44px; padding: 0 var(--space-2); margin: 0; border: 0; border-radius: var(--radius-control); background: transparent; color: inherit; text-align: start; font: inherit;
    transition: background-color var(--dur-press) var(--ease); }
  .hit:active { background: var(--border); }
  .hit[data-phase='pending'] { color: var(--text-muted); }
  .hit[data-phase='error'] { box-shadow: inset 0 0 0 1px var(--crit); }
  .err { padding: var(--space-1) var(--space-2); color: var(--text); }
</style>
