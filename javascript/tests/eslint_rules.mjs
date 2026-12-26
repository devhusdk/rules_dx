import "../private/quality/bin/eslint_hooks.mjs";

const { ESLint } = await import("eslint");
const [overrideConfigFile, ...files] = process.argv.slice(2);
const eslint = new ESLint({ overrideConfigFile });
const rules = {};
for (const file of files) {
	rules[file] = (await eslint.calculateConfigForFile(file)).rules;
}
process.stdout.write(JSON.stringify(rules));
