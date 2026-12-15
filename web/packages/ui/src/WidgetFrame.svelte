<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from './Icon.svelte';
  import type { IconName } from './icon-names';
  import type { FrameState } from './frame';

  interface Props {
    state: FrameState;
    title: string;
    /** Plain-words text for every state except live (DESIGN.md section 10). */
    message?: string;
    actionLabel?: string;
    onaction?: () => void;
    /** Shown in the stale state, for example "2 min ago". */
    age?: string;
    /** Agent unreachable: last values stay visible and muted. The banner is panel level, not here. */
    offline?: boolean;
    selected?: boolean;
    editing?: boolean;
    children?: Snippet;
  }
  let { state, title, message = '', actionLabel = '', onaction, age = '', offline = false, selected = false, editing = false, children }: Props = $props();

  const icons: Record<Exclude<FrameState, 'live'>, IconName> = {
    loading: 'hourglass-medium',
    stale: 'clock',
    'needs-setup': 'gear-six',
    unavailable: 'prohibit',
    error: 'warning-circle'
  };
  const showsBody = $derived(state === 'live' || state === 'stale');
</script>

<div class="frame" class:muted-values={state === 'stale' || offline} class:selected class:editing data-state={state} data-offline={offline ? 'true' : undefined}>
  {#if showsBody}
    <div class="body">{@render children?.()}</div>
    {#if state === 'stale' && age}
      <div class="status"><Icon name="clock" size={16} /><span>{age}</span></div>
    {/if}
  {:else}
    <div class="title">{title}</div>
    <div class="status block" class:crit={state === 'error'} role={state === 'error' ? 'alert' : 'status'}>
      <Icon name={icons[state === 'live' ? 'loading' : state]} size={24} />
      <span class="msg">{message}</span>
    </div>
    {#if actionLabel && onaction}
      <button class="btn act" type="button" onclick={onaction}>{actionLabel}</button>
    {/if}
  {/if}
</div>

<style>
  .frame { height: 100%; min-width: 0; min-height: 0; display: flex; flex-direction: column; gap: var(--inner-gap, var(--space-3));
    position: relative; isolation: isolate; color: var(--text); border: var(--card-border, 0px) solid var(--border); border-radius: var(--radius-widget); padding: var(--pad); overflow: hidden; }
  /* The fill is its own layer so --widget-opacity dims the background and never the text. */
  .frame::before { content: ''; position: absolute; top: 0; right: 0; bottom: 0; left: 0; z-index: -1; border-radius: inherit;
    background: var(--card-bg, var(--surface)); opacity: var(--widget-opacity, 1); }
  /* Stale and offline: last value in muted text. No opacity, so contrast stays at AA. */
  .frame.muted-values { --text: var(--text-muted); }
  .frame.selected { outline: 2px solid var(--accent); outline-offset: 2px; }
  .frame.editing { cursor: grab; }
  .body { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .title { font-size: var(--fs-title); font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .status { display: flex; align-items: center; gap: var(--space-3); color: var(--text-muted); font-size: var(--fs-micro); font-weight: 500; }
  .status.block { font-size: var(--fs-body); font-weight: 400; align-items: flex-start; }
  .status.crit :global(.icon) { color: var(--crit); }
  .msg { min-width: 0; overflow-wrap: anywhere; }
  .act { align-self: flex-start; margin-top: auto; }
</style>


