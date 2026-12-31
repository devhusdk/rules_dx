import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire, Module } from "node:module";
import { availableParallelism, totalmem } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { format } from "node:util";
import { getHeapStatistics, setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";

const MOST_HELD_PER_MILLE = 500;
const MOST_OF_HEAP = 2;
const MOST_WORKERS = 4;
const PER_MILLE = 1000;
const DECLARATION = /\.d(\.[^./\\]+)?\.[cm]?ts$/;
const IN_BINDIR = /[/\\]bazel-out[/\\][^/\\]+[/\\]bin[/\\](.*)$/;

const parsed = new Map();
let settings;

const reuse = (parse, args) => {
	const [fileName, sourceText, language, ...rest] = args;
	if (settings === undefined || !DECLARATION.test(fileName)) {
		return parse(...args);
	}
	const key = JSON.stringify([
		fileName,
		settings,
		typeof language === "object"
			? [
					language.languageVersion,
					language.impliedNodeFormat,
					language.jsDocParsingMode,
				]
			: language,
		...rest,
	]);
	let found = parsed.get(key);
	if (found?.sourceText !== sourceText) {
		found = {
			sourceText,
			file: parse(...args),
		};
		parsed.set(key, found);
	}
	return found.file;
};

const under = (value, create) => {
	const outer = settings;
	settings = value;
	try {
		return create();
	} finally {
		settings = outer;
	}
};

const WRAPPERS = [
	[
		"function createSourceFile(fileName, sourceText, languageVersionOrOptions, setParentNodes = false, scriptKind) {",
		`function createSourceFile(fileName, sourceText, languageVersionOrOptions, setParentNodes = false, scriptKind) {
  return globalThis.dxTsc.reuse(dxParseSourceFile, [fileName, sourceText, languageVersionOrOptions, setParentNodes, scriptKind]);
}
function dxParseSourceFile(fileName, sourceText, languageVersionOrOptions, setParentNodes, scriptKind) {`,
	],
	[
		"function createProgram(_rootNamesOrOptions, _options, _host, _oldProgram, _configFileParsingDiagnostics) {",
		`function createProgram(_rootNamesOrOptions, _options, _host, _oldProgram, _configFileParsingDiagnostics) {
  const options = isArray(_rootNamesOrOptions) ? _options : _rootNamesOrOptions.options;
  return globalThis.dxTsc.under(
    sourceFileAffectingCompilerOptions.map((option) => options[option.name]),
    () => dxCreateProgram(_rootNamesOrOptions, _options, _host, _oldProgram, _configFileParsingDiagnostics),
  );
}
function dxCreateProgram(_rootNamesOrOptions, _options, _host, _oldProgram, _configFileParsingDiagnostics) {`,
	],
];

// Why: on Windows the sandbox of a worker holds links to the outputs in the exec root, and rules_js leaves its node fs patches off there. The real path of an extended tsconfig then leads out of the sandbox, and its rootDirs match no source.
const inSandbox = (realpath) => (path) => {
	const real = realpath(path);
	const [, inside] = IN_BINDIR.exec(real) ?? [];
	if (inside === undefined) {
		return real;
	}
	const staged = join(process.cwd(), inside);
	if (staged === real) {
		return real;
	}
	return existsSync(staged) && realpath(staged) === real ? staged : real;
};

const persists = () => process.argv.includes("--persistent_worker");

export function loadTypeScript(from) {
	const require = createRequire(from);
	const file = require.resolve("typescript/lib/typescript.js");
	if (!persists()) {
		return require(file);
	}
	let source = readFileSync(file, "utf8");
	for (const [declaration, wrapper] of WRAPPERS) {
		const pieces = source.split(declaration);
		if (pieces.length !== 2) {
			throw new Error(
				`tsc_serve: ${file} declares ${pieces.length - 1} times, not once: ${declaration}`,
			);
		}
		source = pieces.join(wrapper);
	}
	globalThis.dxTsc = { reuse, under };
	const loaded = new Module(file);
	loaded.filename = file;
	loaded.paths = Module._nodeModulePaths(dirname(file));
	loaded._compile(source, file);
	const { sys } = loaded.exports;
	sys.realpath = inSandbox(sys.realpath);
	return loaded.exports;
}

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

const expanded = (args) =>
	args.flatMap((arg) => {
		const file = resolve(process.env.JS_BINARY__EXECROOT ?? ".", arg.slice(1));
		return arg.startsWith("@") && existsSync(file)
			? readFileSync(file, "utf8").split("\n").slice(0, -1)
			: [arg];
	});

function run(compile, args) {
	const out = capture(process.stdout);
	const err = capture(process.stderr);
	let code;
	try {
		code = compile(args);
	} catch (error) {
		process.stderr.write(format("%s\n", error.stack ?? error));
		code = 1;
	}
	return { code, stdout: out(), stderr: err().toString("utf8") };
}

function answer(compile, request) {
	if (request[0] !== "--stdout") {
		const { code, stdout, stderr } = run(compile, expanded(request));
		return { exitCode: code, output: stdout.toString("utf8") + stderr };
	}
	const [, stdout, statusFlag, status, ...args] = request;
	if (statusFlag !== "--exit-code-out") {
		throw new Error("tsc_serve: expected --exit-code-out <file>");
	}
	const result = run(compile, args);
	const execroot = process.env.JS_BINARY__EXECROOT;
	writeFileSync(resolve(execroot, stdout), result.stdout);
	writeFileSync(resolve(execroot, status), String(result.code));
	return { exitCode: 0, output: result.stderr };
}

const bounded = () => {
	setFlagsFromString("--expose-gc");
	const collect = runInNewContext("gc");
	const most = Math.min(
		(totalmem() * MOST_HELD_PER_MILLE) /
			PER_MILLE /
			Math.min(availableParallelism(), MOST_WORKERS),
		getHeapStatistics().heap_size_limit / MOST_OF_HEAP,
	);
	const isOver = () => process.memoryUsage().heapUsed > most;
	return () => {
		if (!isOver()) {
			return;
		}
		collect();
		if (isOver()) {
			parsed.clear();
			collect();
		}
	};
};

export async function serve(compile) {
	const args = process.argv.slice(2);
	if (!persists()) {
		const request = expanded(args);
		if (request[0] === "--stdout") {
			process.stderr.write(answer(compile, request).output);
		} else {
			process.exitCode = compile(request);
		}
		return;
	}
	const reply = process.stdout.write.bind(process.stdout);
	const bound = bounded();
	for await (const line of createInterface({ input: process.stdin })) {
		const { arguments: request, requestId = 0 } = JSON.parse(line);
		let exitCode;
		let output;
		try {
			({ exitCode, output } = answer(compile, request));
		} catch (error) {
			exitCode = 1;
			output = error.stack;
		}
		bound();
		reply(`${JSON.stringify({ exitCode, output, requestId })}\n`);
	}
}
