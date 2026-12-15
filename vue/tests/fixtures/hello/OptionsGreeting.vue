<template>
  <p class="options">{{ greeting }}</p>
</template>

<script>
export default {
  data() {
    return { greeting: "hello options" };
  },
};
</script>

<style scoped>
.options {
  color: black;
}
</style>
