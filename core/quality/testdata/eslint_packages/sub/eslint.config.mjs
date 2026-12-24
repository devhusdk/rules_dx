import scoped from "@acme/eslint-plugin";
import root from "../eslint.config.mjs";

export default [
	...root,
	{ plugins: { scoped }, rules: { "scoped/short": "error" } },
];
