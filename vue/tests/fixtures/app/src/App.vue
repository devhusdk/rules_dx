<script setup lang="ts">
import ClickCounter from "./components/ClickCounter.vue";
import SiteHeader from "./components/SiteHeader.vue";
import { useCountStore } from "./stores/count";

const store = useCountStore();
</script>

<template>
  <div class="app">
    <component :is="SiteHeader" title="Hello from Vue" />
    <component :is="ClickCounter" :start="2" @counted="store.record" />
    <p class="total">Last change: {{ store.total }}</p>
  </div>
</template>
