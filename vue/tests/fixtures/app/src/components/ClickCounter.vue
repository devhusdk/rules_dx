<script setup lang="ts">
import { ref } from "vue";

const props = defineProps<{ start: number }>();
const emit = defineEmits<{ counted: [number] }>();
const count = ref(props.start);

function increment(): void {
  count.value += 1;
  emit("counted", count.value);
}
</script>

<template>
  <button class="counter" type="button" @click="increment">
    Count: {{ count }}
  </button>
</template>

<style scoped>
.counter {
  font-weight: bold;
}
</style>
