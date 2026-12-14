<script lang="ts">
  import type { AudioMaster, WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<AudioMaster>(ctx, () => 'audio.master');
  const audio = $derived(topic.state.value);
  const known = $derived(typeof audio?.volume === 'number');
  let dragging: number | null = $state(null);
  let lastSent = 0;
  let failed = $state('');
  const shown = $derived(dragging ?? (typeof audio?.volume === 'number' ? Math.round(audio.volume) : 0));

  async function send(action: string, args?: unknown): Promise<void> {
    failed = '';
    const r = await ctx.act(action, args);
    if (!r.ok) failed = ctx.t('widget.volume.failed', { message: r.error?.message ?? '' });
  }

  function oninput(e: Event): void {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    dragging = v;
    // At most one message every 120 ms while the finger moves; the final value goes out on release.
    const t = Date.now();
    if (t - lastSent >= 120) {
      lastSent = t;
      void send('audio.master.set', { value: v });
    }
  }

  function onchange(e: Event): void {
    const v = Number((e.currentTarget as HTMLInputElement).value);
    dragging = null;
    lastSent = Date.now();
    void send('audio.master.set', { value: v });
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.volume.name')}</div>
<div class="w-main">
  {#if known}
    <span class="w-hero num">{shown}</span><span class="unit">%</span>
  {:else}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {/if}
</div>
<div class="row">
  <button class="btn quiet" type="button" aria-pressed={audio?.muted ? 'true' : 'false'} aria-label={audio?.muted ? ctx.t('widget.volume.unmute') : ctx.t('widget.volume.mute')} onclick={() => send('audio.master.mute', { value: !audio?.muted })}>
    <Icon name={audio?.muted ? 'speaker-slash-fill' : 'speaker-high-fill'} />
  </button>
  <input class="slider" type="range" min="0" max="100" step="1" value={shown} disabled={!known} aria-label={ctx.t('widget.volume.slider')} aria-valuetext="{shown} %" {oninput} {onchange} />
</div>
{#if failed}<div class="fail" role="status">{failed}</div>{/if}

<style>
  .row { display: flex; align-items: center; gap: var(--space-3); }
  .slider { flex: 1; min-width: 0; height: 44px; margin: 0; background: transparent; -webkit-appearance: none; appearance: none; touch-action: pan-x; }
  .slider::-webkit-slider-runnable-track { height: 2px; background: var(--text-muted); }
  .slider::-webkit-slider-thumb { -webkit-appearance: none; width: 20px; height: 28px; margin-top: -13px; border-radius: var(--radius-control); background: var(--text); border: 0; }
  .slider:active::-webkit-slider-thumb { background: var(--accent); }
  .slider:disabled::-webkit-slider-thumb { background: var(--text-muted); }
  .slider::-moz-range-track { height: 2px; background: var(--text-muted); }
  .slider::-moz-range-thumb { width: 20px; height: 28px; border-radius: var(--radius-control); background: var(--text); border: 0; }
  .fail { color: var(--text-muted); font-size: var(--fs-label); }
</style>