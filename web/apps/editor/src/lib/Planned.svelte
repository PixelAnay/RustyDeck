<script lang="ts">
  let { items, label }: { items: string[]; label: string } = $props();
</script>

<section class="planned">
  <h2>{label}</h2>
  <ul>
    {#each items as item (item)}
      <li>{item}</li>
    {/each}
  </ul>
</section>

<style>
  .planned {
    display: grid;
    gap: var(--space-3);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    border-top: var(--line-soft);
  }
  li {
    padding: var(--space-3) 0;
    border-bottom: var(--line-soft);
    color: var(--text-muted);
  }
</style>
