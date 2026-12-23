import fs from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { syncBuiltinESMExports } from "node:module";
import { basename, isAbsolute, relative } from "node:path";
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

// Why: TypeDoc takes a name and a README from any package.json above the sources, and without a sandbox those are files of other targets. TypeScript keeps the original function, since it reads package.json to resolve modules.
function hidePackageJson() {
  const { readFileSync } = fs;
  fs.readFileSync = (file, ...rest) => {
    if (basename(String(file)) === "package.json") {
      throw new Error(`TypeDoc may not read ${file}`);
    }
    return readFileSync(file, ...rest);
  };
  syncBuiltinESMExports();
  fs.readFileSync = readFileSync;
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
  hidePackageJson();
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
