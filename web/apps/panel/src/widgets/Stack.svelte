<script lang="ts">
  // Smart Stack: several widgets in one slot. Only the shown child is mounted, so only its topics are subscribed.
  import { writable, type WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { registry, type WidgetComponent } from './registry';
  import { useStore } from './use.svelte';

  interface Child { type: string; options?: Record<string, unknown> }
  let { ctx }: { ctx: WidgetContext<{ items?: Child[]; interval?: number }> } = $props();
  const opts = useStore(ctx.options);
  const prefs = useStore(ctx.prefsKey ?? writable(''));
  const children = $derived((Array.isArray(opts.value.items) ? opts.value.items : []).filter((c) => c && typeof c.type === 'string' && c.type !== 'stack' && registry.has(c.type)).slice(0, 12));
  let index = $state(0);
  let Comp = $state.raw<WidgetComponent | null>(null);
  const attended = $state(new Set<number>());
  const at = $derived(Math.min(index, Math.max(0, children.length - 1)));
  // A child that formats values is redrawn when the clock or unit choice changes. One with running state keeps running.
  const childStateful = $derived(children[at] ? (registry.get(children[at].type)?.stateful ?? false) : false);

  const childCtx = $derived.by(() => {
    const c = children[at];
    if (!c) return null;
    const i = at;
    return {
      ...ctx,
      options: writable<Record<string, unknown>>(c.options ?? {}),
      attention: (on: boolean) => {
        if (on) attended.add(i);
        else attended.delete(i);
        ctx.attention(attended.size > 0);
        if (on) index = i;
      }
    } as WidgetContext<Record<string, unknown>>;
  });

  $effect(() => {
    const def = children[at] ? registry.get(children[at].type) : undefined;
    Comp = null;
    if (!def) return;
    let alive = true;
    void def.load().then((m) => {
      if (alive) Comp = m.default;
    });
    return () => (alive = false);
  });

  // Rotation timer exists only with an interval and more than one child.
  $effect(() => {
    const s = opts.value.interval;
    if (typeof s !== 'number' || s < 3 || children.length < 2) return;
    const id = setInterval(() => (index = (at + 1) % children.length), s * 1000);
    return () => clearInterval(id);
  });
  $effect(() => () => ctx.attention(false));
  const name = (c: Child): string => ctx.t(registry.get(c.type)?.titleKey ?? 'widget.unknown.name');
</script>

{#if children.length === 0}
  <div class="w-main"><span class="empty">{ctx.t('widget.stack.setup')}</span></div>
{:else}
  <div class="slot">{#if Comp && childCtx}{#key `${at}|${childStateful ? '' : prefs.value}`}<Comp ctx={childCtx} />{/key}{/if}</div>
  {#if children.length > 1}
    <div class="dots" role="tablist" aria-label={ctx.t('widget.stack.name')}>
      {#each children as c, i (i)}
        <button class="dot" type="button" role="tab" aria-selected={i === at ? 'true' : 'false'} aria-label={name(c)} onclick={() => (index = i)}></button>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .slot { flex: 1; min-height: 0; min-width: 0; display: flex; flex-direction: column; gap: var(--space-3); }
  .dots { display: flex; justify-content: center; }
  .dot { width: 44px; height: 24px; padding: 0; border: 0; background: transparent; position: relative; }
  .dot::after { content: ''; position: absolute; top: 9px; left: 17px; width: 10px; height: 6px; border-radius: 3px; background: var(--border); }
  .dot[aria-selected='true']::after { background: var(--text); }
</style>
