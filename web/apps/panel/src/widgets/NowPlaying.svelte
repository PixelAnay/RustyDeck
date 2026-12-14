<script lang="ts">
  import type { MediaNow, WidgetContext } from '@rustydeck/sdk';
  import { Icon } from '@rustydeck/ui';
  import ScaleLine from './ScaleLine.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<MediaNow>(ctx, () => 'media.now');
  const media = $derived(topic.state.value);
  const hasTrack = $derived(!!media?.title);
  const frac = $derived(
    typeof media?.positionMs === 'number' && typeof media?.durationMs === 'number' && media.durationMs > 0
      ? Math.min(1, Math.max(0, media.positionMs / media.durationMs))
      : null
  );
  let failed = $state('');

  async function run(action: string): Promise<void> {
    failed = '';
    const r = await ctx.act(action);
    if (!r.ok) failed = ctx.t('widget.nowPlaying.failed', { message: r.error?.message ?? '' });
  }
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.nowPlaying.name')}</div>
{#if hasTrack}
  <div class="meta">
    <div class="track" title={media?.title}>{media?.title}</div>
    {#if media?.artist}<div class="artist" title={media.artist}>{media.artist}</div>{/if}
  </div>
  <ScaleLine {frac} mode="fill" />
{:else}
  <div class="w-main"><span class="idle">{ctx.t('widget.nowPlaying.idle')}</span></div>
{/if}
<div class="controls">
  <button class="btn quiet" type="button" aria-label={ctx.t('widget.nowPlaying.prev')} onclick={() => run('media.prev')}><Icon name="skip-back" /></button>
  <button class="btn" type="button" aria-label={media?.playing ? ctx.t('widget.nowPlaying.pause') : ctx.t('widget.nowPlaying.play')} aria-pressed={media?.playing ? 'true' : 'false'} onclick={() => run('media.playPause')}>
    <Icon name={media?.playing ? 'pause-fill' : 'play-fill'} />
  </button>
  <button class="btn quiet" type="button" aria-label={ctx.t('widget.nowPlaying.next')} onclick={() => run('media.next')}><Icon name="skip-forward" /></button>
</div>
{#if failed}<div class="fail" role="status">{failed}</div>{/if}

<style>
  .meta { flex: 1; min-height: 0; display: flex; flex-direction: column; justify-content: center; min-width: 0; }
  .track { font-size: var(--fs-title); font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .artist { font-size: var(--fs-body); color: var(--text-muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .idle { color: var(--text-muted); font-size: var(--fs-body); }
  .controls { display: flex; justify-content: center; gap: var(--space-3); }
  .fail { color: var(--text-muted); font-size: var(--fs-label); }
</style>