<script lang="ts">
  let { text, stayLabel, goLabel, onstay, onnow }: { text: string; stayLabel: string; goLabel: string; onstay: () => void; onnow: () => void } = $props();
</script>

<div class="card" role="alertdialog" aria-label={text}>
  <span class="text">{text}</span>
  <button class="btn" type="button" onclick={onstay}>{stayLabel}</button>
  <button class="btn primary" type="button" onclick={onnow}>{goLabel}</button>
</div>

<style>
  .card { position: absolute; inset-inline: var(--edge); bottom: var(--edge); z-index: 25; display: flex; align-items: center; gap: var(--space-3);
    padding: var(--space-3) var(--space-4); background: var(--surface-raised); border: 1px solid var(--border); border-radius: var(--radius-sheet); }
  .text { flex: 1; min-width: 0; font-size: var(--fs-body); }
</style>
