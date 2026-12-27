import "./eslint_hooks.mjs";

const { ESLint } = await import("eslint");
const [overrideConfigFile, ...files] = process.argv.slice(2);
const eslint = new ESLint({ overrideConfigFile });
const rules = await Promise.all(
	files.map(async (file) => [
		file,
		(await eslint.calculateConfigForFile(file)).rules,
	]),
);
process.stdout.write(JSON.stringify(Object.fromEntries(rules)));
