import react from "@eslint-react/eslint-plugin";
import reactHooks from "eslint-plugin-react-hooks";
import shipped from "./.dx/config/eslint/config.mjs";

export default [
  ...shipped,
  { files: ["**/*.jsx"], ...reactHooks.configs.flat.recommended },
  { files: ["**/*.jsx"], ...react.configs.recommended },
];
