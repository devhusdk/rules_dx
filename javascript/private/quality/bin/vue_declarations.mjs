import { createRequire } from "node:module";
import { resolve } from "node:path";
import { loadTypeScript, serve } from "../typescript/tsc_serve.mjs";
import { shownPath } from "./tsc_common.mjs";

const require = createRequire(import.meta.url);
const ts = loadTypeScript(import.meta.url);
const {
	proxyCreateProgram,
} = require("@volar/typescript/lib/node/proxyCreateProgram");
const vue = createRequire(require.resolve("vue-tsc/package.json"))(
	"@vue/language-core",
);

function fail(message) {
	process.stderr.write(`vue_declarations: ${message}\n`);
	return 1;
}

function main(args) {
	const flag = args.indexOf("--project");
	if (flag < 0 || !args[flag + 1]) {
		return fail("--project <tsconfig> is required");
	}
	const project = resolve(args[flag + 1]);
	const { fileNames, options, vueOptions } = vue.createParsedCommandLine(
		ts,
		ts.sys,
		project,
	);
	if (!fileNames) {
		return fail(`${shownPath(project)}: the tsconfig cannot be read`);
	}
	options.allowNonTsExtensions = true;
	const createProgram = proxyCreateProgram(ts, ts.createProgram, () => [
		vue.createVueLanguagePlugin(ts, options, vueOptions, (id) => id),
	]);
	const program = createProgram({
		rootNames: fileNames,
		options,
		host: ts.createCompilerHost(options),
	});

	for (const component of fileNames.filter((file) => file.endsWith(".vue"))) {
		let declaration;
		program.emit(
			program.getSourceFile(component),
			(_file, text) => {
				declaration = text;
			},
			undefined,
			true,
			undefined,
			true,
		);
		if (declaration === undefined) {
			return fail(`${shownPath(component)}: no declaration was written`);
		}
		ts.sys.writeFile(`${component}.d.ts`, declaration);
	}
	return 0;
}

await serve(main);
