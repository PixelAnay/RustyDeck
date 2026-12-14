<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import PluginFrame from './PluginFrame.svelte';
  import { parseList } from './sandbox';
  import { useStore } from './use.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string; html?: string; reads?: string; actions?: string }> } = $props();
  const opts = useStore(ctx.options);
  const reads = $derived(parseList(opts.value.reads));
  const actions = $derived(parseList(opts.value.actions));
</script>

{#if opts.value.label}<div class="w-label">{opts.value.label}</div>{/if}
<PluginFrame {ctx} html={opts.value.html ?? ''} {reads} {actions} title={opts.value.label ?? ctx.t('widget.customHtml.name')} />
