<script setup lang="ts">
import { computed } from "vue";
import type { LabelProps } from "../labels";

const props = defineProps<{ label: LabelProps }>();
const text = computed(() => props.label.text);
</script>

<template>
  <p>{{ text }}</p>
</template>
