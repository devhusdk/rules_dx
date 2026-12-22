<template>
  <div class="hello">{{ message }}</div>
</template>

<script setup lang="ts">
import { helper } from "./helper.js";

const message = helper("world");
</script>

<style scoped>
.hello {
  color: black;
}
</style>
