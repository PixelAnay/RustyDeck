<script lang="ts">
  import type { PushFull, WidgetContext } from '@rustydeck/sdk';
  import { Icon, ICON_NAMES, type IconName } from '@rustydeck/ui';
  import { useStore, useTopic } from './use.svelte';
  import { pushKey } from './push-key';

  let { ctx }: { ctx: WidgetContext<{ key?: string; label?: string; unit?: string }> } = $props();
  const opts = useStore(ctx.options);
  const size = useStore(ctx.size);
  const topic = useTopic<PushFull>(ctx, () => (pushKey(opts.value.key) ? `push.${pushKey(opts.value.key)}` : null));
  const pushed = $derived(topic.state.value);
  const raw = $derived(pushed?.value ?? null);
  // A pushed value can be a number, text, a boolean, a list (shown joined) or an object (not shown: it has no single reading).
  const text = $derived.by((): string | null => {
    if (raw === null || raw === undefined) return null;
    if (typeof raw === 'number') return ctx.fmt.number(raw);
    if (typeof raw === 'boolean') return ctx.t(raw ? 'widget.value.on' : 'widget.value.off');
    if (Array.isArray(raw)) return raw.length === 0 ? null : raw.slice(0, 8).map((x) => (typeof x === 'number' ? ctx.fmt.number(x) : typeof x === 'object' ? '' : String(x))).filter(Boolean).join(', ') || null;
    return typeof raw === 'object' ? null : String(raw);
  });
  const unit = $derived(opts.value.unit ?? pushed?.unit ?? '');
  const label = $derived(opts.value.label ?? pushed?.title ?? pushed?.label ?? opts.value.key ?? '');
  const level = $derived(pushed?.level === 'ok' || pushed?.level === 'warn' ? pushed.level : pushed?.level === 'crit' || pushed?.level === 'error' ? 'crit' : 'info');
  // After a ttl the agent keeps the key with no value. Say so, and when it last had one.
  const stale = $derived(pushed?.expired === true && typeof pushed.updatedMs === 'number');
  const icon = $derived(typeof pushed?.icon === 'string' && (ICON_NAMES as readonly string[]).includes(pushed.icon) ? (pushed.icon as IconName) : null);
  const progress = $derived(typeof pushed?.progress === 'number' ? Math.max(0, Math.min(100, pushed.progress)) : null);
  const items = $derived(
    (Array.isArray(pushed?.items) ? pushed.items : [])
      .map((i) => (typeof i === 'string' ? { text: i, done: false } : { text: String(i?.text ?? ''), done: !!i?.done }))
      .filter((i) => i.text !== '')
      .slice(0, Math.max(1, size.value.h * 2 - 2))
  );
</script>

<div class="w-label">{label}</div>
<div class="w-main" data-level={level}>
  {#if icon}<span class="mark"><Icon name={icon} size={28} /></span>{/if}
  {#if text === null}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {:else}
    <span class="w-hero num val">{text}</span>{#if unit}<span class="unit">{unit}</span>{/if}
  {/if}
</div>
{#if stale && text === null}<div class="sub">{ctx.t('widget.value.expired')}: {ctx.t('widget.value.updated', { time: ctx.fmt.relative(pushed?.updatedMs) })}</div>{:else if pushed?.sub}<div class="sub">{pushed.sub}</div>{/if}
{#if progress !== null}<div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(progress)}><span style="width: {progress}%"></span></div>{/if}
{#if items.length > 0}
  <ul class="lines">{#each items as i, n (n)}<li class:done={i.done}>{i.text}</li>{/each}</ul>
{/if}

<style>
  .mark { align-self: center; margin-inline-end: var(--space-3); color: var(--text-muted); }
  [data-level='ok'] .mark { color: var(--ok); }
  [data-level='warn'] .mark { color: var(--warn); }
  [data-level='crit'] .mark { color: var(--crit); }
  .sub { font-size: var(--fs-label); color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bar { height: 4px; background: var(--border); border-radius: 2px; overflow: hidden; }
  .bar > span { display: block; height: 100%; background: var(--text-muted); }
  [data-level='ok'] ~ .bar > span { background: var(--ok); }
  [data-level='warn'] ~ .bar > span { background: var(--warn); }
  [data-level='crit'] ~ .bar > span { background: var(--crit); }
  .lines { list-style: none; margin: 0; padding: 0; font-size: var(--fs-body); overflow: hidden; }
  .lines .done { color: var(--text-muted); text-decoration: line-through; }
</style>

