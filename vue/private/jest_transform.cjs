"use strict";

const { createRequire, stripTypeScriptTypes } = require("node:module");
const path = require("node:path");

function withSources(map, filename, src) {
	if (!map) {
		return undefined;
	}
	map.sources = [path.basename(filename)];
	map.sourcesContent = [src];
	return map;
}

function isTypeScript(descriptor) {
	return (descriptor.scriptSetup ?? descriptor.script)?.lang === "ts";
}

function compileScriptSetup(sfc, descriptor, id) {
	const script = sfc.compileScript(descriptor, {
		id,
		inlineTemplate: true,
		sourceMap: true,
	});
	return { code: script.content, map: script.map };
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
			compilerOptions: {
				bindingMetadata: script ? script.bindings : undefined,
				expressionPlugins: isTypeScript(descriptor) ? ["typescript"] : [],
			},
		});
		if (template.errors.length > 0) {
			const [error] = template.errors;
			throw typeof error === "string"
				? new Error(`${filename}: ${error}`)
				: error;
		}
		code += `\n${template.code}\n_sfc_main.render = render;`;
	}
	return {
		code: `${code}\nexport default _sfc_main;\n`,
		map: script ? script.map : undefined,
	};
}

function process(src, filename, options) {
	const req = createRequire(path.join(options.config.rootDir, "package.json"));
	const sfc = req("@vue/compiler-sfc");
	const { descriptor, errors } = sfc.parse(src, {
		filename: filename.split(path.sep).join("/"),
		sourceMap: true,
	});
	if (errors.length > 0) {
		throw errors[0];
	}
	const id = path.basename(filename);
	const compiled = descriptor.scriptSetup
		? compileScriptSetup(sfc, descriptor, id)
		: compileWithoutScriptSetup(sfc, descriptor, id, filename);
	return {
		code: isTypeScript(descriptor)
			? stripTypeScriptTypes(compiled.code)
			: compiled.code,
		map: withSources(compiled.map, filename, src),
	};
}

module.exports = { process };
