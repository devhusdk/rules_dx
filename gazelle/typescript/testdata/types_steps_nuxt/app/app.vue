<script setup lang="ts">
import { fmt } from "~/lib/format";
import type { Name } from "#shared/name";

const shown: Name = fmt(1);
</script>

<template>
  <p>{{ shown }}</p>
</template>
