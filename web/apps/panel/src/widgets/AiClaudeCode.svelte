<script lang="ts">
  import type { WidgetContext } from '@rustydeck/sdk';
  import AiPanel from './AiPanel.svelte';

  let { ctx }: { ctx: WidgetContext<{ label?: string }> } = $props();
</script>

<AiPanel {ctx} plugin="ai-claude-code" />