<template>
  <p class="options">{{ greeting }}</p>
</template>

<script lang="ts">
import { defineComponent } from "vue";

export default defineComponent({
  data(): { greeting: string } {
    return { greeting: "hello options" };
  },
});
</script>

<style scoped>
.options {
  color: black;
}
</style>
