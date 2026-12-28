<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{ text: string }>();
const shown = computed(() => props.text.trim());
</script>

<template>
  <span>{{ shown }}</span>
</template>
