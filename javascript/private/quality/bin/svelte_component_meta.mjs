import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import {
  Failure,
  byName,
  checkTypes,
  clean,
  componentNames,
  entryFile,
  installLoadGuard,
  lineOf,
  parseArgs,
  posix,
  propDefaults,
  propMember,
  readConfig,
  relative,
  run,
  toolVersion,
  writeMeta,
} from "./component_meta_common.mjs";

const SHIMS = ["svelte-shims-v4.d.ts", "svelte-jsx-v4.d.ts"];

const svelteFileOf = (generatedName) => generatedName.slice(0, -".ts".length);

function errorLine(error) {
  return error?.start?.line ?? error?.loc?.line ?? 0;
}

async function main() {
  const args = parseArgs(process.argv.slice(2));
  const cwd = process.cwd();
  installLoadGuard("svelte2tsx");
  const require = createRequire(import.meta.url);
  const ts = (await import("typescript")).default;
  const { svelte2tsx } = await import("svelte2tsx");
  const { TraceMap, originalPositionFor } = await import("@jridgewell/trace-mapping");
  const tools = {
    svelte: toolVersion("svelte"),
    svelte2tsx: toolVersion("svelte2tsx"),
    typescript: ts.version,
  };

  const tsconfigPath = path.resolve(args.tsconfig);
  const { json } = readConfig(ts, tsconfigPath);
  const parsed = ts.parseJsonConfigFileContent(json, ts.sys, path.dirname(tsconfigPath), {}, tsconfigPath);
  const options = { ...parsed.options, noEmit: true, allowArbitraryExtensions: true };

  const generated = new Map();
  function generate(svelteFile, shown) {
    const key = `${svelteFile}.ts`;
    if (generated.has(key)) {
      return generated.get(key);
    }
    const source = fs.readFileSync(svelteFile, "utf8");
    let result;
    try {
      result = svelte2tsx(source, { filename: svelteFile, isTsFile: true, mode: "ts" });
    } catch (error) {
      throw new Failure(2, `${shown}:${errorLine(error)}: ${clean(error.message)}`);
    }
    const entry = { code: result.code, trace: new TraceMap(result.map) };
    generated.set(key, entry);
    return entry;
  }

  const files = [];
  for (const entry of args.entries) {
    const file = entryFile(entry);
    generate(file, entry);
    files.push({ entry, file });
  }

  const shimDir = path.dirname(require.resolve("svelte2tsx/package.json"));
  const shims = SHIMS.map((name) => posix(path.join(shimDir, name)));

  const host = ts.createCompilerHost(options);
  const isGenerated = (name) => name.endsWith(".svelte.ts") && fs.existsSync(svelteFileOf(name));
  const readFile = host.readFile.bind(host);
  host.readFile = (name) => (isGenerated(name) ? generate(svelteFileOf(name), svelteFileOf(name)).code : readFile(name));
  const fileExists = host.fileExists.bind(host);
  host.fileExists = (name) => isGenerated(name) || fileExists(name);
  const getSourceFile = host.getSourceFile.bind(host);
  host.getSourceFile = (name, languageVersion, ...rest) => {
    if (isGenerated(name)) {
      return ts.createSourceFile(name, generate(svelteFileOf(name), svelteFileOf(name)).code, languageVersion, true, ts.ScriptKind.TS);
    }
    return getSourceFile(name, languageVersion, ...rest);
  };
  host.resolveModuleNames = (names, containing) =>
    names.map((name) => {
      if (name.endsWith(".svelte")) {
        const target = `${posix(path.resolve(path.dirname(containing), name))}.ts`;
        return isGenerated(target) ? { resolvedFileName: target, extension: ts.Extension.Ts } : undefined;
      }
      return ts.resolveModuleName(name, containing, options, host).resolvedModule;
    });

  const program = ts.createProgram([...files.map((f) => `${f.file}.ts`), ...shims], options, host);
  const checker = program.getTypeChecker();

  function original(item, position) {
    const at = item.getLineAndCharacterOfPosition(position);
    const found = originalPositionFor(generated.get(item.fileName).trace, { line: at.line + 1, column: at.character });
    return found.line ?? 0;
  }

  const sourceCache = new Map();
  function locate(declaration) {
    const item = declaration.getSourceFile();
    const start = declaration.getStart(item);
    if (generated.has(item.fileName)) {
      return { file: relative(svelteFileOf(item.fileName), cwd), line: original(item, start) };
    }
    const shown = relative(item.fileName, cwd);
    if (shown === "") {
      return { file: "", line: 0 };
    }
    if (!sourceCache.has(item.fileName)) {
      sourceCache.set(item.fileName, fs.readFileSync(item.fileName, "utf8"));
    }
    return { file: shown, line: lineOf(sourceCache.get(item.fileName), start) };
  }

  const components = [];
  const componentName = componentNames();
  for (const { entry, file } of files) {
    const item = program.getSourceFile(`${file}.ts`);
    if (!item) {
      throw new Failure(2, `${entry}: not part of the type-checked program`);
    }
    checkTypes(ts, program, { source: item, entry, lineAt: (start = 0) => original(item, start) });
    const moduleSymbol = checker.getSymbolAtLocation(item);
    const exported = moduleSymbol && checker.getExportsOfModule(moduleSymbol).find((s) => s.name === "default");
    const signature =
      exported &&
      checker
        .getTypeOfSymbol(exported.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(exported) : exported)
        .getCallSignatures()[0];
    const propsParameter = signature?.parameters[1];
    if (!propsParameter) {
      throw new Failure(2, `${entry}: only Svelte 5 components with $props() are supported`);
    }
    const propsType = checker.getTypeOfSymbol(propsParameter);
    const defaults = propDefaults(ts, item, (node) => ts.isCallExpression(node) && node.expression.getText(item) === "$props");
    const props = [];
    const slots = [];
    for (const symbol of checker.getPropertiesOfType(propsType)) {
      if (symbol.name.startsWith("$$")) {
        continue;
      }
      const declaration = symbol.declarations?.[0];
      const where = declaration ? locate(declaration) : { file: "", line: 0 };
      const { member, required } = propMember(ts, checker, symbol, where);
      if (/^Snippet(<|$)/.test(member.type)) {
        slots.push(member);
      } else {
        props.push({ ...member, required, default: defaults.get(symbol.name) ?? null });
      }
    }
    const name = componentName(entry);
    components.push({
      name,
      display_name: path.basename(entry),
      file: relative(file, cwd),
      line: 1,
      description: "",
      props: props.sort(byName),
      events: [],
      slots: slots.sort(byName),
      exposed: [],
    });
  }
  writeMeta(args.out, "svelte", tools, components);
}

await run("svelte_component_meta", main);
