import fs from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { syncBuiltinESMExports } from "node:module";
import { isAbsolute, join, relative, sep } from "node:path";
import { inspect } from "node:util";
import * as td from "typedoc";

const AFTER_CONFIG_FILES = 300;

const ExitCodes = {
  Ok: 0,
  OptionError: 1,
  CompileError: 3,
  ValidationError: 4,
  OutputError: 5,
  ExceptionThrown: 6,
};

function filteredContainer(container) {
  const dropped = new Set();
  const proxy = new Proxy(container, {
    get(target, prop) {
      if (prop === "setValue") {
        return (key, setting, configPath) => {
          if (configPath === undefined) {
            return target.setValue(key, setting);
          }
          dropped.add(key);
        };
      }
      const value = Reflect.get(target, prop, target);
      return typeof value === "function" ? value.bind(target) : value;
    },
  });
  return { proxy, dropped };
}

class FilteredTSConfigReader {
  name = "filtered-tsconfig";
  order = 200;
  supportsPackages = false;
  #inner = new td.TSConfigReader();

  read(container, logger, cwd, usedFile) {
    const { proxy, dropped } = filteredContainer(container);
    const result = this.#inner.read(proxy, logger, cwd, usedFile);
    if (dropped.size > 0) {
      logger.info(
        `Ignoring typedocOptions from tsconfig (${[...dropped].join(", ")}); ` +
          "set TypeDoc options through the rule's options attribute.",
      );
    }
    return result;
  }
}

function declaredPaths(list, root) {
  const fromRoot = (path) => relative(root, String(path)).split(sep).join("/");
  const listed = fs.readFileSync(list, "utf8").split("\n").filter(Boolean);
  const directories = new Set([""]);
  for (const file of listed) {
    for (let end = file.lastIndexOf("/"); end > 0; end = file.lastIndexOf("/", end - 1)) {
      directories.add(file.slice(0, end));
    }
  }
  // Why: TypeDoc and TypeScript read a symlink through its real path, which the list does not name.
  const files = new Set([...listed, ...listed.map((file) => fromRoot(fs.realpathSync(join(root, file))))]);
  return (path) => {
    const segments = fromRoot(path).split("/");
    return (
      segments.includes("node_modules") ||
      directories.has(segments.join("/")) ||
      segments.some((_, index) => files.has(segments.slice(0, index + 1).join("/")))
    );
  };
}

// Why: without a sandbox TypeDoc finds the files of other targets, such as a package.json or README above the sources or a file a comment links to. TypeScript keeps the original functions, since tsc resolves modules the same way.
function hideUndeclaredFiles(isDeclared) {
  const { existsSync, readFileSync, readdirSync, statSync } = fs;
  const original = { existsSync, readFileSync, readdirSync, statSync };
  const refusing = (read) => (path, ...rest) => {
    if (!isDeclared(path)) {
      throw Object.assign(new Error(`ENOENT: ${path} is not an input of this action`), { code: "ENOENT" });
    }
    return read(path, ...rest);
  };
  fs.existsSync = (path) => isDeclared(path) && existsSync(path);
  fs.readFileSync = refusing(readFileSync);
  fs.statSync = refusing(statSync);
  fs.readdirSync = (path, ...rest) =>
    refusing(readdirSync)(path, ...rest).filter((entry) => isDeclared(join(String(path), entry.name ?? entry)));
  syncBuiltinESMExports();
  Object.assign(fs, original);
}

function relativeSymbolPaths(json, cwd) {
  for (const symbol of Object.values(json.symbolIdMap ?? {})) {
    if (symbol.packageName === td.ReflectionSymbolId.UNKNOWN_PACKAGE && isAbsolute(symbol.packagePath)) {
      symbol.packagePath = relative(cwd, symbol.packagePath).split("\\").join("/");
    }
  }
  return json;
}

async function relativizeJson(file) {
  const json = JSON.parse(await readFile(file, "utf8"));
  await writeFile(file, JSON.stringify(relativeSymbolPaths(json, process.cwd()), null, "\t"));
}

async function run(app) {
  const opt = (name) => app.options.getValue(name);
  if (opt("watch")) {
    app.logger.error("--watch is not supported by the isolated TypeDoc launcher.");
    return ExitCodes.OptionError;
  }
  if (opt("plugin").length > 0) {
    app.logger.error("Plugins are not supported by the isolated TypeDoc launcher.");
    return ExitCodes.OptionError;
  }
  if (app.logger.hasErrors()) {
    return ExitCodes.OptionError;
  }
  if (opt("treatWarningsAsErrors") && app.logger.hasWarnings()) {
    return ExitCodes.OptionError;
  }
  const project = await app.convert();
  if (!project) {
    return ExitCodes.CompileError;
  }
  if (opt("treatWarningsAsErrors") && app.logger.hasWarnings()) {
    return ExitCodes.CompileError;
  }
  const preValidationWarnCount = app.logger.warningCount;
  app.validate(project);
  const hadValidationWarnings =
    app.logger.warningCount !== preValidationWarnCount || app.logger.validationWarningCount !== 0;
  if (app.logger.hasErrors()) {
    return ExitCodes.ValidationError;
  }
  if (hadValidationWarnings && (opt("treatWarningsAsErrors") || opt("treatValidationWarningsAsErrors"))) {
    return ExitCodes.ValidationError;
  }
  if (opt("emit") !== "none") {
    await app.generateOutputs(project);
    if (opt("json")) {
      await relativizeJson(opt("json"));
    }
    if (app.logger.hasErrors()) {
      return ExitCodes.OutputError;
    }
    if (opt("treatWarningsAsErrors") && app.logger.hasWarnings()) {
      return ExitCodes.OutputError;
    }
  }
  return ExitCodes.Ok;
}

async function main() {
  let app;
  const [list, root] = process.argv.splice(2, 2);
  hideUndeclaredFiles(declaredPaths(list, root));
  try {
    app = await td.Application.bootstrap({}, [
      new td.ArgumentsReader(0),
      new FilteredTSConfigReader(),
      new td.ArgumentsReader(AFTER_CONFIG_FILES).ignoreErrors(),
    ]);
    const exitCode = await run(app);
    const { errorCount, warningCount } = app.logger;
    if (errorCount) {
      app.logger.error(td.i18n.found_0_errors_and_1_warnings(errorCount.toString(), warningCount.toString()));
    } else if (warningCount) {
      app.logger.warn(td.i18n.found_0_errors_and_1_warnings(errorCount.toString(), warningCount.toString()));
    }
    process.exit(exitCode);
  } catch (error) {
    process.stderr.write(`TypeDoc exiting with unexpected error:\n${inspect(error)}\n`);
    process.exit(ExitCodes.ExceptionThrown);
  }
}

void main();
