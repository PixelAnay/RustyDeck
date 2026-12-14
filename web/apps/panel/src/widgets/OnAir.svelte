<script lang="ts">
  import type { SysPrivacy, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<SysPrivacy>(ctx, () => 'sys.privacy');
  const p = $derived(topic.state.value);
  const live = $derived(p?.micInUse === true || p?.cameraInUse === true);
  // Windows gives no answer for either: say so instead of claiming the PC is quiet.
  const unknown = $derived(!live && typeof p?.micInUse !== 'boolean' && typeof p?.cameraInUse !== 'boolean');
  $effect(() => ctx.attention(live));
  const apps = (on: boolean | null | undefined, list: string[] | undefined): string => (on && Array.isArray(list) && list.length > 0 ? ` ${list.slice(0, 3).join(', ')}` : '');
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.onAir.name')}</div>
<div class="w-main" data-live={live ? 'true' : 'false'}>
  {#if unknown}
    <span class="w-nodata">{ctx.t('common.noData')}</span>
  {:else}
    <span class="w-hero state">{ctx.t(live ? 'widget.onAir.on' : 'widget.onAir.off')}</span>
  {/if}
</div>
<div class="chips">
  <span class="chip" data-on={p?.micInUse ? 'true' : 'false'}>{ctx.t('widget.onAir.mic')}{apps(p?.micInUse, p?.micApps)}</span>
  <span class="chip" data-on={p?.cameraInUse ? 'true' : 'false'}>{ctx.t('widget.onAir.camera')}{apps(p?.cameraInUse, p?.cameraApps)}</span>
</div>

<style>
  .state { color: var(--text-muted); }
  [data-live='true'] .state { color: var(--crit); }
</style>