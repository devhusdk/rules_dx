import path from "node:path";
import ts from "typescript";

const JAVASCRIPT = /\.[cm]?jsx?$/;
const TYPESCRIPT = /(?<!\.d)\.(?:([cm]?)ts|tsx)$/;

function projectFiles(args) {
	const { options, fileNames } = ts.parseCommandLine(args, ts.sys.readFile);
	if (!options.project) {
		return fileNames;
	}
	const project = ts.sys.directoryExists(options.project)
		? path.join(options.project, "tsconfig.json")
		: options.project;
	return (
		ts.getParsedCommandLineOfConfigFile(project, options, {
			...ts.sys,
			onUnRecoverableConfigFileDiagnostic: () => undefined,
		})?.fileNames ?? []
	);
}

function isSourceOfDependency(args) {
	const key = (file) => {
		const full = path.resolve(file);
		return ts.sys.useCaseSensitiveFileNames ? full : full.toLowerCase();
	};
	const own = new Set(projectFiles(args).map(key));
	return (file) =>
		TYPESCRIPT.test(file) &&
		!own.has(key(file)) &&
		ts.sys.fileExists(file.replace(TYPESCRIPT, ".d.$1ts"));
}

function setsDeclaration(options) {
	const file = options.configFilePath;
	if (!file) {
		return Boolean(options.declaration);
	}
	const { compilerOptions = {}, ...config } = ts.readConfigFile(
		file,
		ts.sys.readFile,
	).config;
	const { declaration: _, ...others } = compilerOptions;
	return Boolean(
		ts.parseJsonConfigFileContent(
			{ ...config, compilerOptions: others },
			ts.sys,
			path.dirname(file),
			undefined,
			file,
		).options.declaration,
	);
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
	const isHidden = isSourceOfDependency(args);
	const system = {
		...ts.sys,
		fileExists: (file) => ts.sys.fileExists(file) && !isHidden(file),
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
	ts.executeCommandLine(
		system,
		(program) => {
			compiled = program.getProgram?.() ?? program;
		},
		[...args, "--noEmitOnError", "false"],
	);
	const finish = () => {
		ts.sys.write(output.join(""));
		process.exitCode = status;
	};
	const options = compiled?.getCompilerOptions();
	if (
		status === 0 ||
		!isWritten ||
		!options?.declaration ||
		options.isolatedDeclarations ||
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
		process.exitCode = status;
		return;
	}
	if (!options.noEmit) {
		for (const file of new Set(unnamed.map((diagnostic) => diagnostic.file))) {
			writeDeclarations(compiled, file);
		}
	}
}

main(process.argv.slice(2));
