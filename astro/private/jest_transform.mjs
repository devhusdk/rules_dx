import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

async function processAsync(src, filename, options) {
	const req = createRequire(path.join(options.config.rootDir, "package.json"));
	const { transform } = await import(
		pathToFileURL(req.resolve("@astrojs/compiler-rs/async")).href
	);
	const result = await transform(src, {
		filename,
		sourcemap: "external",
		internalURL: "astro/compiler-runtime",
		resultScopedSlot: true,
		inlineComponentAssets: true,
		resolvePath: (specifier) => specifier,
	});
	const error = result.diagnostics.find((diag) => diag.severity === "error");
	if (error) {
		throw new Error(`${filename}: ${error.text}`);
	}
	const map = JSON.parse(
		typeof result.map === "string" ? result.map : JSON.stringify(result.map),
	);
	map.sources = [path.basename(filename)];
	map.sourcesContent = [src];
	return { code: result.code, map };
}

export default { processAsync };
