<script lang="ts">
  import type { AudioMic, WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';
  import { rateLimited } from './throttle';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<AudioMic>(ctx, () => 'audio.mic');
  const mic = $derived(topic.state.value);
  const known = $derived(mic?.available !== false && (typeof mic?.muted === 'boolean' || typeof mic?.volume === 'number'));
  let failed = $state('');
  let dragging = $state<number | null>(null);
  const shown = $derived(dragging ?? (typeof mic?.volume === 'number' ? Math.round(mic.volume) : 0));

  async function send(action: string, args: unknown): Promise<void> {
    failed = '';
    const r = await ctx.act(action, args);
    if (!r.ok) failed = ctx.t('widget.microphone.failed', { message: r.error?.message ?? '' });
  }
  const limit = rateLimited((v) => void send('mic.set', { value: v }));
</script>

<div class="w-label">{opts.value.label ?? mic?.name ?? ctx.t('widget.microphone.name')}</div>
<div class="w-main">
  {#if known}
    <button class="btn big" type="button" disabled={typeof mic?.muted !== 'boolean'} aria-pressed={mic?.muted ? 'true' : 'false'} onclick={() => send('mic.mute', { value: !mic?.muted })}>
      <Icon name={mic?.muted ? 'speaker-slash-fill' : 'speaker-high-fill'} />
      <span>{ctx.t(mic?.muted ? 'widget.microphone.muted' : 'widget.microphone.live')}</span>
    </button>
  {:else}
    <span class="w-nodata">{'\u2002'}{ctx.t('common.noData')}</span>
  {/if}
</div>
<div class="row">
  <input
    class="slider"
    type="range" min="0" max="100" step="1" value={shown} disabled={!known || typeof mic?.volume !== 'number'}
    aria-label={ctx.t('widget.microphone.slider')} aria-valuetext="{shown} %"
    oninput={(e) => { const n = Number((e.currentTarget as HTMLInputElement).value); dragging = n; limit.move(n); }}
    onchange={(e) => { const n = Number((e.currentTarget as HTMLInputElement).value); dragging = null; limit.end(n); }}
  />
</div>
{#if failed}<div class="fail" role="status">{failed}</div>{/if}

<style>
  .big { gap: var(--space-3); padding: 0 var(--space-5); }
  .w-main { align-items: center; gap: var(--space-4); }
</style>


