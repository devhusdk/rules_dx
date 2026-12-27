<script setup lang="ts">
import type { Node } from "estree";
import { capitalize } from "lodash";
import { ref } from "vue";

const root = ref<Node>();
const title = capitalize("tree");
</script>

<template>
  <p>{{ title }} {{ root }}</p>
</template>
