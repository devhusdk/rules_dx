import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { setFallbackDirs } from "stylelint/lib/utils/getModulePath.mjs";

const PACKAGES = [
	"stylelint-config-recess-order",
	"stylelint-config-standard",
	"stylelint-order",
	"stylelint-scss",
];

setFallbackDirs([
	import.meta.dirname,
	...PACKAGES.map((name) => dirname(fileURLToPath(import.meta.resolve(name)))),
]);

await import(
	new URL("bin/stylelint.mjs", import.meta.resolve("stylelint/package.json"))
		.href
);
