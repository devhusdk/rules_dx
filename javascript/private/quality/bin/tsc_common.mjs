import { readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";

const oneLine = (message) => message.replace(/\s*\r?\n\s*/g, " ");

const ruleName = (value) =>
  String(value)
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, "_");

export const shownPath = (path) => relative(process.cwd(), path).replaceAll("\\", "/");

export function fail(name, message) {
  process.stderr.write(`${name}: ${message}\n`);
  process.exit(1);
}

export function projectArg(name) {
  const flag = process.argv.indexOf("--project");
  const project = flag >= 0 ? process.argv[flag + 1] : undefined;
  if (!project) {
    fail(name, "--project <tsconfig> is required");
  }
  return project;
}

export const fromTypeScript = ({ source }) => source === "ts" || source === "js";

export function errorLine(framework, path, start, { source, code, message }) {
  const rule = fromTypeScript({ source }) && code > 0 ? `TS${code}` : `${framework}/${ruleName(code ?? source)}`;
  return `${path}(${start.line + 1},${start.character + 1}): error ${rule}: ${oneLine(message)}`;
}

export function reportAndExit(lines) {
  if (lines.length === 0) {
    process.exit(0);
  }
  process.stdout.write(`${lines.join("\n")}\n`);
  process.exit(2);
}

export async function reportParseErrors(framework, parse) {
  const project = resolve(projectArg(`${framework}_tsc`));
  const files = JSON.parse(readFileSync(project, "utf8")).files ?? [];
  let failed = false;
  for (const file of files.filter((name) => name.endsWith(`.${framework}`))) {
    const path = resolve(dirname(project), file);
    for (const { line, column, rule, message } of await parse(path, readFileSync(path, "utf8"))) {
      failed = true;
      process.stdout.write(`${shownPath(path)}(${line},${column}): error ${framework}/${ruleName(rule)}: ${oneLine(message)}\n`);
    }
  }
  process.on("exit", (code) => {
    if (failed && code === 0) {
      process.exitCode = 2;
    }
  });
}
