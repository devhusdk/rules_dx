<script setup lang="ts">
import { ref } from "vue";

const count = ref<number>("one");
</script>

<template>
  <p>{{ count }}</p>
</template>
