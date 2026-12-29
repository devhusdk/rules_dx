<script setup lang="ts">
import { fmt } from "~/lib/format";

const count = ref(1);
const shown = computed(() => fmt(count.value));
</script>

<template>
  <div>
    <p>{{ shown }}</p>
  </div>
</template>
