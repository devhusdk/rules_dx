<template>
  <p class="options">{{ greeting }}</p>
</template>

<script>
import { defineComponent } from "vue";

export default defineComponent({
  data() {
    return { greeting: "hello options" };
  },
});
</script>

<style scoped>
.options {
  color: black;
}
</style>
