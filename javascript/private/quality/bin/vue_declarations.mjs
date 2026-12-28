import { createRequire } from "node:module";
import { resolve } from "node:path";
import { fail, projectArg, shownPath } from "./tsc_common.mjs";

const NAME = "vue_declarations";
const require = createRequire(import.meta.url);
const ts = require("typescript");
const {
	proxyCreateProgram,
} = require("@volar/typescript/lib/node/proxyCreateProgram");
const vue = createRequire(require.resolve("vue-tsc/package.json"))(
	"@vue/language-core",
);

const project = resolve(projectArg(NAME));
const { fileNames, options, vueOptions } = vue.createParsedCommandLine(
	ts,
	ts.sys,
	project,
);
if (!fileNames) {
	fail(NAME, `${shownPath(project)}: the tsconfig cannot be read`);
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
		fail(NAME, `${shownPath(component)}: no declaration was written`);
	}
	ts.sys.writeFile(`${component}.d.ts`, declaration);
}
