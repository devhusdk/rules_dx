<template>
  <p class="typed">{{ greeting }}</p>
</template>

<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{ name: string }>();
const greeting = computed((): string => `hello ${props.name}`);
</script>
