<script lang="ts">
  import spriteUrl from '../icons/sprite.svg?url';
  import type { IconName } from './icon-names';

  /** Decorative by default. For an icon that stands alone, wrap it in a button with an aria-label. */
  let { name, size = 24 }: { name: IconName; size?: number } = $props();
</script>

<svg class="icon" width={size} height={size} viewBox="0 0 256 256" aria-hidden="true" focusable="false">
  <use href="{spriteUrl}#{name}" />
</svg>

<style>
  .icon { flex: none; fill: currentColor; }
</style>
