import { createRequire, registerHooks } from "node:module";
import { totalmem } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { rebase } from "./eslint_hooks.mjs";

const require = createRequire(import.meta.url);
const PERMILLE = 1000;
const CLEAR_CACHES = /[\\/]typescript-estree[\\/]dist[\\/]clear-caches\.js$/;

const clearTypeScriptPrograms = () => {
	for (const [path, loaded] of Object.entries(require.cache)) {
		if (CLEAR_CACHES.test(path)) {
			loaded.exports.clearCaches();
		}
	}
};

const capture = (stream) => {
	const { write } = stream;
	const chunks = [];
	stream.write = (chunk, encoding, done) => {
		chunks.push(
			Buffer.from(chunk, typeof encoding === "string" ? encoding : "utf8"),
		);
		(typeof encoding === "function" ? encoding : done)?.();
		return true;
	};
	return () => {
		stream.write = write;
		return Buffer.concat(chunks);
	};
};

// Why: node evaluates a module once, and a config file reads its tsconfig and folder when it is evaluated.
const reloadOwnModules = (request) => {
	registerHooks({
		resolve: (specifier, context, nextResolve) => {
			const found = nextResolve(specifier, context);
			const url = new URL(found.url);
			if (
				!context.conditions.includes("import") ||
				url.protocol !== "file:" ||
				url.pathname.includes("/node_modules/")
			) {
				return found;
			}
			url.searchParams.set("dx-request", request());
			return { ...found, url: url.href };
		},
	});
};

export const serve = async (eslintRoot) => {
	const cli = require(join(eslintRoot, "lib", "cli.js"));
	const reply = process.stdout.write.bind(process.stdout);
	const launched = { ...process.env };
	const home = process.cwd();
	let requests = 0;
	reloadOwnModules(() => requests);
	for await (const line of createInterface({ input: process.stdin })) {
		const { argv, cwd, env } = JSON.parse(line);
		requests += 1;
		process.env = { ...launched, ...env };
		process.chdir(cwd);
		rebase();
		const out = capture(process.stdout);
		const err = capture(process.stderr);
		let code;
		try {
			code = await cli.execute(["node", "eslint", ...argv], null, true);
		} catch (error) {
			process.stderr.write(
				`\nOops! Something went wrong! :(\n\n${error.stack}\n`,
			);
			code = 2;
		}
		const stdout = out();
		const stderr = err();
		clearTypeScriptPrograms();
		process.chdir(home);
		const held = Math.ceil((process.memoryUsage.rss() * PERMILLE) / totalmem());
		reply(`ran ${code} ${stdout.length} ${stderr.length} ${held}\n`);
		reply(stdout);
		reply(stderr);
	}
};
