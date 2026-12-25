"use strict";

const fs = require("node:fs");
const path = require("node:path");
const process = require("node:process");

function fail(message) {
  process.stdout.write(`::error::${message}\n`);
  process.exit(1);
}

const ownerOnly = 0o600;
const ownerExecutable = 0o700;
const keyName = "x-buildbuddy-api-key";
const shell = `#!/bin/sh
key_name=${keyName}
h="\${REMOTE_CACHE_HEADER:-\${key_name}=\${BUILDBUDDY_API_KEY}}"
if [ "\${h}" = "\${key_name}=" ] && [ -r "\${0%/*}/header" ]; then IFS= read -r h < "\${0%/*}/header"; fi
printf '{"headers":{"%s":["%s"]}}\\n' "\${h%%=*}" "\${h#*=}"
`;
const batch =
  `@if not defined REMOTE_CACHE_HEADER if defined BUILDBUDDY_API_KEY set "REMOTE_CACHE_HEADER=${keyName}=%BUILDBUDDY_API_KEY%"\r\n` +
  '@if not defined REMOTE_CACHE_HEADER if exist "%~dp0header" set /p REMOTE_CACHE_HEADER=<"%~dp0header"\r\n' +
  '@for /f "tokens=1* delims==" %%a in ("%REMOTE_CACHE_HEADER%") do @echo {"headers":{"%%a":["%%b"]}}\r\n';

let host = "remote.buildbuddy.io";
let args = process.env.DX_REMOTE_CACHE_ARG || "";
const configured = process.env.REMOTE_CACHE_HEADER || "";
const key = process.env.BUILDBUDDY_API_KEY || "";
if (configured !== "" || key !== "") {
  const header = configured === "" ? `${keyName}=${key}` : configured;
  const at = header.indexOf("=");
  const name = at < 0 ? header : header.slice(0, at);
  const value = at < 0 ? header : header.slice(at + 1);
  if (at < 0 || name === "" || value === "") {
    fail("REMOTE_CACHE_HEADER must look like name=value");
  }
  if (/["\\%&|<>^]/.test(name + value)) {
    fail(
      'The remote cache header has a character the credential helper cannot carry: one of " \\ % & | < > ^',
    );
  }
  if (configured !== "") {
    host = args.replace(/^--remote_cache=/, "");
    host = host.replace(/^.*?:\/\//, "");
    [host] = host.split("/");
    host = host.slice(host.lastIndexOf("@") + 1);
    host = host.split(":")[0] || "remote.buildbuddy.io";
  }
  const dir = path.join(process.env.RUNNER_TEMP, "dx-credential-helper");
  fs.mkdirSync(dir, { recursive: true });
  const windows = process.env.RUNNER_OS === "Windows";
  let helper = path.join(dir, windows ? "helper.bat" : "helper.sh");
  fs.writeFileSync(helper, windows ? batch : shell, { mode: ownerExecutable });
  fs.chmodSync(helper, ownerExecutable);
  const saved = path.join(dir, "header");
  fs.writeFileSync(saved, `${name}=${value}\n`, { mode: ownerOnly });
  fs.chmodSync(saved, ownerOnly);
  if (windows) {
    helper = helper.replace(/\\/g, "/");
  }
  args = `${args === "" ? "" : `${args} `}--credential_helper=${host}=${helper}`;
}
if (args !== "") {
  fs.appendFileSync(process.env.GITHUB_ENV, `BB_ARGS=${args}\n`);
  const nestedRoot = process.env["INPUT_NESTED-ROOT"] || "";
  if (nestedRoot !== "") {
    const flags = args.split(/\s+/);
    if (!flags.some((flag) => flag.startsWith("--remote_cache="))) {
      flags.unshift(`--remote_cache=grpcs://${host}`);
    }
    flags.push("--remote_upload_local_results");
    fs.writeFileSync(
      path.join(nestedRoot, "remote.bazelrc"),
      flags.map((flag) => `common ${flag}\n`).join(""),
    );
  }
}
