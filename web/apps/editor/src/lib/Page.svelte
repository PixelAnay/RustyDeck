<script lang="ts">
  import type { Snippet } from 'svelte';

  let { title, lead, children }: { title: string; lead: string; children: Snippet } = $props();
</script>

<section class="page">
  <header>
    <h1 id="page-title" tabindex="-1">{title}</h1>
    <p class="lead">{lead}</p>
  </header>
  <div class="body">
    {@render children()}
  </div>
</section>

<style>
  .page {
    display: grid;
    gap: var(--space-6);
    max-width: 52rem;
  }
  header {
    display: grid;
    gap: var(--space-2);
    padding-bottom: var(--space-4);
    border-bottom: var(--line-soft);
  }
  h1:focus {
    outline: none;
  }
  .lead {
    color: var(--text-muted);
    max-width: 60ch;
  }
  .body {
    display: grid;
    gap: var(--space-6);
  }
</style>
