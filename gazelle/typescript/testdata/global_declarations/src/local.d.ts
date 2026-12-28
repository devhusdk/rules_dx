declare global {
  interface Window {
    theme: import("./theme").Theme;
  }
}
import type { Theme } from "./theme";
