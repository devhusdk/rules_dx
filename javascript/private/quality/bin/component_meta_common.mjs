import fs from "node:fs";
import Module, { createRequire } from "node:module";
import path from "node:path";
import { inspect } from "node:util";

const SCHEMA = "dx-component-meta/1";
const NO_INPUTS_FOUND = 18003;

export class Failure extends Error {
  constructor(code, message) {
    super(message);
    this.code = code;
  }
}

export const posix = (p) => p.split(path.sep).join("/");

export const byName = (a, b) => {
  if (a.name === b.name) {
    return 0;
  }
  return a.name < b.name ? -1 : 1;
};

export function clean(text) {
  return String(text ?? "").replace(/\r\n?/g, "\n");
}

export function toolVersion(name) {
  return JSON.parse(fs.readFileSync(createRequire(import.meta.url).resolve(`${name}/package.json`), "utf8")).version;
}

export function entryFile(entry) {
  const file = posix(path.resolve(entry));
  if (!fs.existsSync(file)) {
    throw new Failure(2, `entry ${entry} does not exist`);
  }
  return file;
}

export function componentNames() {
  const seen = new Set();
  return (entry) => {
    const name = path.basename(entry).replace(/\.[^.]+$/, "");
    if (seen.has(name)) {
      throw new Failure(2, `${entry}: duplicate component name ${name}`);
    }
    seen.add(name);
    return name;
  };
}

export function lineOf(text, offset) {
  let line = 1;
  for (let i = 0; i < offset && i < text.length; i += 1) {
    if (text.charCodeAt(i) === 10) {
      line += 1;
    }
  }
  return line;
}

export function installLoadGuard(packageName) {
  const here = createRequire(import.meta.url);
  const resolved = fs.realpathSync(here.resolve(`${packageName}/package.json`));
  const marker = `${path.sep}node_modules${path.sep}`;
  const at = resolved.indexOf(marker);
  if (at < 0) {
    throw new Failure(1, `cannot locate the launcher node_modules from ${resolved}`);
  }
  const root = resolved.slice(0, at + marker.length - 1);
  const launcher = fs.realpathSync(new URL(import.meta.url));
  const original = Module._resolveFilename;
  Module._resolveFilename = function (request, parent, ...rest) {
    const filename = original.call(this, request, parent, ...rest);
    if (path.isAbsolute(filename)) {
      const real = fs.existsSync(filename) ? fs.realpathSync(filename) : filename;
      if (real !== launcher && !real.startsWith(root + path.sep)) {
        throw new Error(`refusing to load ${filename} from outside the launcher node_modules`);
      }
    }
    return filename;
  };
}

export function parseArgs(argv) {
  const out = { entries: [] };
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (value === undefined || value === "") {
      throw new Failure(1, `${flag} needs a value`);
    }
    if (flag === "--entry") {
      out.entries.push(value);
    } else if (flag === "--tsconfig" || flag === "--out") {
      if (out[flag.slice(2)] !== undefined) {
        throw new Failure(1, `${flag} given more than once`);
      }
      out[flag.slice(2)] = value;
    } else {
      throw new Failure(1, `unknown argument '${flag}'`);
    }
  }
  if (!out.tsconfig || !out.out || out.entries.length === 0) {
    throw new Failure(1, "usage: --tsconfig FILE --out FILE --entry FILE [--entry FILE]...");
  }
  return out;
}

export function readConfig(ts, tsconfigPath) {
  const text = ts.sys.readFile(tsconfigPath);
  if (text === undefined) {
    throw new Failure(1, `cannot read ${tsconfigPath}`);
  }
  const read = ts.readConfigFile(tsconfigPath, ts.sys.readFile);
  if (read.error) {
    throw new Failure(1, ts.flattenDiagnosticMessageText(read.error.messageText, "\n"));
  }
  const files = new Set();
  const host = {
    ...ts.sys,
    readFile(fileName) {
      if (!fileName.endsWith("/package.json")) {
        files.add(fileName);
      }
      return ts.sys.readFile(fileName);
    },
    readDirectory: () => [],
  };
  const parsed = ts.parseJsonConfigFileContent(read.config, host, path.dirname(path.resolve(tsconfigPath)), {}, path.resolve(tsconfigPath));
  const errors = parsed.errors.filter((e) => e.code !== NO_INPUTS_FOUND);
  if (errors.length > 0) {
    throw new Failure(1, errors.map((e) => ts.flattenDiagnosticMessageText(e.messageText, "\n")).join("\n"));
  }
  files.add(path.resolve(tsconfigPath));
  return { json: read.config, files };
}

export function checkTypes(ts, program, { source, entry, lineAt }) {
  const errors = [...program.getSyntacticDiagnostics(source), ...program.getSemanticDiagnostics(source)].filter(
    (d) => d.category === ts.DiagnosticCategory.Error,
  );
  if (errors.length > 0) {
    const lines = errors.map((d) => {
      const where = lineAt ? `${entry}:${lineAt(d.start)}` : entry;
      return `${where}: TS${d.code}: ${ts.flattenDiagnosticMessageText(d.messageText, "\n")}`;
    });
    throw new Failure(2, lines.join("\n"));
  }
}

export function docText(ts, checker, symbol) {
  return clean(ts.displayPartsToString(symbol.getDocumentationComment(checker)));
}

export function docTags(ts, checker, symbol) {
  return symbol.getJsDocTags(checker).map((t) => ({ name: t.name, text: clean(ts.displayPartsToString(t.text)) }));
}

function unwrap(text) {
  if (!text.startsWith("(") || !text.endsWith(")")) {
    return text;
  }
  let depth = 0;
  for (let i = 0; i < text.length - 1; i += 1) {
    if (text[i] === "(") {
      depth += 1;
    } else if (text[i] === ")") {
      depth -= 1;
    }
    if (depth === 0) {
      return text;
    }
  }
  return text.slice(1, -1);
}

export function hasFlag(flags, flag) {
  return Math.floor(flags / flag) % 2 === 1;
}

export function propMember(ts, checker, symbol, where) {
  const text = checker.typeToString(checker.getTypeOfSymbol(symbol), undefined, ts.TypeFormatFlags.NoTruncation);
  const required = !hasFlag(symbol.flags, ts.SymbolFlags.Optional);
  const member = {
    name: symbol.name,
    description: docText(ts, checker, symbol),
    type: clean(required ? text : unwrap(text.replace(/ \| undefined$/, ""))),
    tags: docTags(ts, checker, symbol),
    file: where.file,
    line: where.line,
  };
  return { member, required };
}

export function propDefaults(ts, source, isProps) {
  const found = new Map();
  const visit = (node) => {
    if (ts.isVariableDeclaration(node) && ts.isObjectBindingPattern(node.name) && node.initializer && isProps(node.initializer)) {
      for (const element of node.name.elements) {
        if (element.initializer) {
          found.set((element.propertyName ?? element.name).getText(source), clean(element.initializer.getText(source)));
        }
      }
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
}

export function relative(file, cwd) {
  const rel = posix(path.relative(cwd, file));
  if (rel === "" || rel.startsWith("..") || path.isAbsolute(rel) || rel.split("/").includes("node_modules")) {
    return "";
  }
  return rel;
}

export function writeMeta(out, framework, tools, components) {
  components.sort(byName);
  const output = { schema: SCHEMA, framework, tools, components };
  fs.writeFileSync(out, `${JSON.stringify(output, null, 2)}\n`);
}

export async function run(name, main) {
  try {
    await main();
    process.exit(0);
  } catch (error) {
    if (error instanceof Failure) {
      process.stderr.write(`${name}: ${error.message}\n`);
      process.exit(error.code);
    }
    process.stderr.write(`${name}: unexpected error\n${inspect(error)}\n`);
    process.exit(2);
  }
}
