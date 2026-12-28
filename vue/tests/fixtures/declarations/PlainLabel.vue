<script>
import { defineComponent } from "vue";

export default defineComponent({
  props: { text: { type: String, required: true } },
});
</script>

<template>
  <span>{{ text }}</span>
</template>
