import { sep } from "node:path";
import { fileURLToPath } from "node:url";
import { setFallbackDirs } from "stylelint/lib/utils/getModulePath.mjs";

const PACKAGES = [
	"stylelint-config-recess-order",
	"stylelint-config-standard",
	"stylelint-order",
	"stylelint-scss",
];

const installDir = (name) => {
	const entry = fileURLToPath(import.meta.resolve(name));
	return entry.slice(0, entry.lastIndexOf(`${sep}node_modules${sep}`));
};

setFallbackDirs(PACKAGES.map(installDir));

await import(
	new URL("bin/stylelint.mjs", import.meta.resolve("stylelint/package.json"))
		.href
);
