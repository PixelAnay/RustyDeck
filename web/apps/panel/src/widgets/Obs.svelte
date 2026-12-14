<script lang="ts">
  import type { ObsState, WidgetContext } from '@rustydeck/sdk';
  import './ext.css';
  import HoldButton from './HoldButton.svelte';
  import { useStore, useTopic } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
  const opts = useStore(ctx.options);
  const topic = useTopic<ObsState>(ctx, () => 'obs.state');
  const obs = $derived(topic.state.value);
  const scenes = $derived(Array.isArray(obs?.scenes) ? obs.scenes.slice(0, 8) : []);
  let failed = $state('');
  async function send(action: string, args: unknown): Promise<void> {
    failed = '';
    const r = await ctx.act(action, args);
    if (!r.ok) failed = ctx.t('widget.obs.failed', { message: r.error?.message ?? '' });
  }
  $effect(() => ctx.attention(obs?.streaming === true));
</script>

<div class="w-label">{opts.value.label ?? ctx.t('widget.obs.name')}</div>
{#if obs?.connected === false}
  <div class="w-main"><span class="empty">{obs.error ?? ctx.t('widget.obs.notConnected')}</span></div>
{:else}
  <div class="btns">
    {#each scenes as s (s)}
      <button class="btn" type="button" aria-pressed={obs?.current_scene === s ? 'true' : 'false'} title={s} onclick={() => send('obs.setScene', { scene: s })}>{s}</button>
    {/each}
  </div>
  <div class="btns">
    <button class="btn" type="button" aria-pressed={obs?.recording ? 'true' : 'false'} onclick={() => send('obs.record', { mode: 'toggle' })}>{ctx.t(obs?.recording ? 'widget.obs.stopRecording' : 'widget.obs.record')}</button>
    {#if obs?.streaming}
      <button class="btn" type="button" onclick={() => send('obs.stream', { mode: 'stop' })}>{ctx.t('widget.obs.stopStream')}</button>
    {:else}
      <!-- Going live is the one OBS action with an audience, so it asks for a hold. The hold is local: the agent treats obs.stream as a normal action. -->
      <HoldButton {ctx} local action="obs.stream" args={{ mode: 'start' }} label={ctx.t('widget.obs.startStream')} holdLabel={ctx.t('widget.obs.holding')} onfail={(m) => (failed = ctx.t('widget.obs.failed', { message: m }))} />
    {/if}
  </div>
  <div class="chips">
    {#if obs?.recording}<span class="chip" data-on="true">{ctx.t(obs.record_paused ? 'widget.obs.paused' : 'widget.obs.recording')}</span>{/if}
    {#if obs?.streaming}<span class="chip" data-on="true">{ctx.t('widget.obs.live')}</span>{/if}
  </div>
{/if}
{#if failed}<div class="fail" role="status">{failed}</div>{/if}
