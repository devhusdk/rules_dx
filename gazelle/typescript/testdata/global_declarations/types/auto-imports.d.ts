import type { Ref } from "vue";

declare global {
  const ref: <T>(value: T) => Ref<T>;
}

export {};
