import path from "node:path";
import { loadTypeScript, serve } from "./tsc_serve.mjs";

const ts = loadTypeScript(import.meta.url);

const JAVASCRIPT = /\.[cm]?jsx?$/;
const TYPESCRIPT = /(?<!\.d)\.(?:([cm]?)ts|tsx)$/;
const DECLARATION = /^(.*)\.d\.([cm]?)ts$/;
const UNTYPED_JAVASCRIPT =
	/^.*Could not find a declaration file for module '\..*\r?\n(?:[ \t].*\r?\n)*/gm;
const UNTYPED_JAVASCRIPT_HINT =
	'  To import JavaScript, set "allowJs": true or "noImplicitAny": false in tsconfig.json.\n';

function parseProject(args) {
	const { options, fileNames } = ts.parseCommandLine(args, ts.sys.readFile);
	if (!options.project) {
		return { options, fileNames };
	}
	const project = ts.sys.directoryExists(options.project)
		? path.join(options.project, "tsconfig.json")
		: options.project;
	return (
		ts.getParsedCommandLineOfConfigFile(project, options, {
			...ts.sys,
			onUnRecoverableConfigFileDiagnostic: () => undefined,
		}) ?? { options, fileNames: [] }
	);
}

function ownKeys(files) {
	const key = (file) => {
		const full = path.resolve(file);
		return ts.sys.useCaseSensitiveFileNames ? full : full.toLowerCase();
	};
	const own = new Set(files.map(key));
	return (file) => own.has(key(file));
}

function isSourceOfDependency(isOwn) {
	return (file) =>
		TYPESCRIPT.test(file) &&
		!isOwn(file) &&
		ts.sys.fileExists(file.replace(TYPESCRIPT, ".d.$1ts"));
}

function inheritedOptions(options, names) {
	const file = options.configFilePath;
	if (!file) {
		return options;
	}
	const { compilerOptions = {}, ...config } = ts.readConfigFile(
		file,
		ts.sys.readFile,
	).config;
	const others = Object.fromEntries(
		Object.entries(compilerOptions).filter(([name]) => !names.includes(name)),
	);
	return ts.parseJsonConfigFileContent(
		{ ...config, compilerOptions: others },
		ts.sys,
		path.dirname(file),
		undefined,
		file,
	).options;
}

function setsDeclaration(options) {
	return Boolean(inheritedOptions(options, ["declaration"]).declaration);
}

function allowsJavaScript(options) {
	const inherited = inheritedOptions(options, ["allowJs", "checkJs"]);
	return Boolean(inherited.allowJs ?? inherited.checkJs);
}

function javaScriptDeclarations(options, isOwn) {
	const settings = {
		...options,
		allowJs: true,
		checkJs: false,
		composite: false,
		declaration: true,
		declarationDir: undefined,
		emitDeclarationOnly: true,
		incremental: false,
		isolatedDeclarations: false,
		noEmit: false,
		noEmitOnError: false,
		outDir: undefined,
		outFile: undefined,
		rootDir: undefined,
		tsBuildInfoFile: undefined,
	};
	const host = ts.createCompilerHost(settings);
	const { getSourceFile } = host;
	const parsed = new Map();
	host.getSourceFile = (file, ...rest) => {
		if (!parsed.has(file)) {
			parsed.set(file, getSourceFile(file, ...rest));
		}
		return parsed.get(file);
	};
	const sourceOf = (file) => {
		const [, stem, kind] = DECLARATION.exec(file) ?? [];
		if (stem === undefined || file.includes("/node_modules/")) {
			return undefined;
		}
		const extensions = kind ? [`.${kind}js`] : [".js", ".jsx"];
		return extensions
			.map((extension) => stem + extension)
			.find((source) => ts.sys.fileExists(source) && !isOwn(source));
	};
	const read = (source) => {
		let text = "export {};\n";
		const program = ts.createProgram([source], settings, host);
		program.emit(
			program.getSourceFile(source),
			(file, content) => {
				if (DECLARATION.test(file)) {
					text = content;
				}
			},
			undefined,
			true,
			undefined,
			true,
		);
		return text;
	};
	return { sourceOf, read };
}

function jsxElement(program, sourceFile, node) {
	const base = ts.getJSXImplicitImportBase(
		program.getCompilerOptions(),
		sourceFile,
	);
	if (base) {
		return `import("${base}/jsx-runtime").JSX.Element`;
	}
	const checker = program.getTypeChecker();
	const { symbol } = checker.getTypeAtLocation(node);
	return symbol?.parent?.parent
		? `${checker.getJsxNamespace(node)}.JSX.Element`
		: "JSX.Element";
}

function sourceAsDeclaration(program, sourceFile) {
	const pieces = [];
	let end = 0;
	const visit = (node) => {
		if (
			ts.isJsxElement(node) ||
			ts.isJsxSelfClosingElement(node) ||
			ts.isJsxFragment(node)
		) {
			const start = node.getStart(sourceFile);
			const lines = node.getText(sourceFile).split("\n").length - 1;
			pieces.push(
				sourceFile.text.slice(end, start),
				`(null! as ${jsxElement(program, sourceFile, node)}${"\n".repeat(lines)})`,
			);
			({ end } = node);
			return;
		}
		ts.forEachChild(node, visit);
	};
	visit(sourceFile);
	const text = [...pieces, sourceFile.text.slice(end)].join("");
	const isScopeClosed = sourceFile.statements.some(
		(statement) =>
			ts.isExportDeclaration(statement) || ts.isExportAssignment(statement),
	);
	return `// @ts-nocheck\n${text.replace(/^#!/, "//")}\n${isScopeClosed ? "" : "export {};\n"}`;
}

function lineMappings(sourceFile) {
	const lines = sourceFile.getLineStarts().length;
	return `;AAAA${";AACA".repeat(lines - 1)}`;
}

function writeDeclarations(program, sourceFile) {
	const write = (file, text) => {
		if (JAVASCRIPT.test(sourceFile.fileName)) {
			ts.sys.writeFile(file, text);
		} else if (file.endsWith(".map")) {
			const map = { ...JSON.parse(text), mappings: lineMappings(sourceFile) };
			ts.sys.writeFile(file, JSON.stringify(map));
		} else {
			const comment = /\n\/\/# sourceMappingURL=.*\s*$/.exec(text)?.[0] ?? "";
			ts.sys.writeFile(
				file,
				sourceAsDeclaration(program, sourceFile) + comment.trimStart(),
			);
		}
	};
	program.emit(sourceFile, write, undefined, true, undefined, true);
}

function otherErrors(program) {
	const syntax = [
		...program.getConfigFileParsingDiagnostics(),
		...program.getSyntacticDiagnostics(),
	];
	if (syntax.length > 0) {
		return syntax;
	}
	const global = [
		...program.getOptionsDiagnostics(),
		...program.getGlobalDiagnostics(),
	];
	return global.length > 0 ? global : program.getSemanticDiagnostics();
}

function main(args) {
	const output = [];
	let compiled;
	let status = 0;
	let isWritten = true;
	const project = parseProject(args);
	const isOwn = ownKeys(project.fileNames);
	const isHidden = isSourceOfDependency(isOwn);
	const declarations = allowsJavaScript(project.options)
		? javaScriptDeclarations(project.options, isOwn)
		: undefined;
	const system = {
		...ts.sys,
		fileExists: (file) =>
			ts.sys.fileExists(file)
				? !isHidden(file)
				: declarations?.sourceOf(file) !== undefined,
		readFile: (file, encoding) => {
			const source = ts.sys.fileExists(file)
				? undefined
				: declarations?.sourceOf(file);
			return source
				? declarations.read(source)
				: ts.sys.readFile(file, encoding);
		},
		exit: (code) => {
			status = code;
		},
		write: (text) => output.push(text),
		writeFile: (...file) => {
			try {
				ts.sys.writeFile(...file);
			} catch (error) {
				isWritten = false;
				throw error;
			}
		},
	};
	const libraryChecks =
		project.options.skipLibCheck === undefined ? ["--skipLibCheck"] : [];
	ts.executeCommandLine(
		system,
		(program) => {
			compiled = program.getProgram?.() ?? program;
		},
		[...args, ...libraryChecks, "--noEmitOnError", "false"],
	);
	const finish = () => {
		const text = output.join("");
		ts.sys.write(
			text.replace(UNTYPED_JAVASCRIPT, `$&${UNTYPED_JAVASCRIPT_HINT}`),
		);
		return status;
	};
	const options = compiled?.getCompilerOptions();
	if (
		status === 0 ||
		!isWritten ||
		!options?.declaration ||
		options.isolatedDeclarations ||
		process.env.DX_TSC_DECLARATIONS_ASKED ||
		setsDeclaration(options)
	) {
		return finish();
	}
	const unnamed = compiled.getDeclarationDiagnostics();
	const errors = otherErrors(compiled);
	if (unnamed.length === 0) {
		return finish();
	}
	if (errors.length > 0) {
		const report = ts.createDiagnosticReporter(ts.sys, options.pretty);
		ts.sortAndDeduplicateDiagnostics(errors).forEach(report);
		return status;
	}
	if (!options.noEmit) {
		for (const file of new Set(unnamed.map((diagnostic) => diagnostic.file))) {
			writeDeclarations(compiled, file);
		}
	}
	return 0;
}

await serve(main);
