"use strict";

const { createRequire } = require("node:module");
const path = require("node:path");

function withSources(map, filename, src) {
	if (!map) {
		return undefined;
	}
	map.sources = [filename];
	map.sourcesContent = [src];
	return map;
}

function compileWithoutScriptSetup(sfc, descriptor, id, filename) {
	const script = descriptor.script
		? sfc.compileScript(descriptor, {
				id,
				genDefaultAs: "_sfc_main",
				sourceMap: true,
			})
		: null;
	let code = script ? script.content : "const _sfc_main = {};";
	if (descriptor.template) {
		const template = sfc.compileTemplate({
			source: descriptor.template.content,
			filename,
			id,
			scoped: descriptor.styles.some((style) => style.scoped),
			compilerOptions: { bindingMetadata: script ? script.bindings : undefined },
		});
		if (template.errors.length > 0) {
			const [error] = template.errors;
			throw typeof error === "string" ? new Error(`${filename}: ${error}`) : error;
		}
		code += `\n${template.code}\n_sfc_main.render = render;`;
	}
	return { code: `${code}\nexport default _sfc_main;\n`, map: script ? script.map : undefined };
}

function process(src, filename, options) {
	const req = createRequire(path.join(options.config.rootDir, "package.json"));
	const sfc = req("@vue/compiler-sfc");
	const { descriptor, errors } = sfc.parse(src, { filename, sourceMap: true });
	if (errors.length > 0) {
		throw errors[0];
	}
	const id = path.basename(filename);
	if (!descriptor.scriptSetup) {
		const compiled = compileWithoutScriptSetup(sfc, descriptor, id, filename);
		return { code: compiled.code, map: withSources(compiled.map, filename, src) };
	}
	const script = sfc.compileScript(descriptor, {
		id,
		inlineTemplate: true,
		sourceMap: true,
	});
	return { code: script.content, map: withSources(script.map, filename, src) };
}

module.exports = { process };
