<script lang="ts">
  let now = $state(new Date());
  $effect(() => {
    const id = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(id);
  });
  const text = $derived(now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
</script>

<div class="label">{now.toLocaleDateString([], { weekday: 'long', day: 'numeric', month: 'short' })}</div>
<div class="clock">{text}</div>
