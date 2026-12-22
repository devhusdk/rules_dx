<script lang="ts">
  let { label }: { label: string } = $props();
</script>

<p class="badge">{label}</p>

<style>
  .badge {
    color: teal;
  }
</style>
