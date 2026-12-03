"use strict";

// Only a custom cache host needs this. remote.buildbuddy.io authenticates through
// tools/buildbuddy-credential-helper.* named in .bazelrc, so no step writes anything for it.
const fs = require("fs");
const path = require("path");
const process = require("process");

function fail(message) {
  process.stdout.write(`::error::${message}\n`);
  process.exit(1);
}

const sh = `#!/bin/sh
h="$REMOTE_CACHE_HEADER"
printf '{"headers":{"%s":["%s"]}}\\n' "\${h%%=*}" "\${h#*=}"
`;
const bat =
  '@for /f "tokens=1* delims==" %%a in ("%REMOTE_CACHE_HEADER%") do @echo {"headers":{"%%a":["%%b"]}}\r\n';

// With no custom host, REMOTE_CACHE_HEADER reaches remote.buildbuddy.io through the .bazelrc helper.
const header = process.env.REMOTE_CACHE_HEADER || "";
const args = process.env.DX_REMOTE_CACHE_ARG || "";
let flags = args;
if (header !== "") {
  const at = header.indexOf("=");
  const name = at < 0 ? header : header.slice(0, at);
  const value = at < 0 ? "" : header.slice(at + 1);
  if (name === "" || value === "") {
    fail("REMOTE_CACHE_HEADER must look like name=value");
  }
  if (/["\\%&|<>^]/.test(name + value)) {
    fail(
      'The remote cache header has a character the credential helper cannot carry: one of " \\ % & | < > ^',
    );
  }
  let host = args.replace(/^--remote_cache=/, "");
  host = host.replace(/^.*?:\/\//, "");
  host = host.split("/")[0];
  host = host.slice(host.lastIndexOf("@") + 1);
  host = host.split(":")[0];
  if (host !== "") {
    const dir = path.join(process.env.RUNNER_TEMP, "dx-credential-helper");
    fs.mkdirSync(dir, { recursive: true });
    const windows = process.env.RUNNER_OS === "Windows";
    let helper = path.join(dir, windows ? "helper.bat" : "helper.sh");
    fs.writeFileSync(helper, windows ? bat : sh, { mode: 0o700 });
    fs.chmodSync(helper, 0o700);
    if (windows) {
      helper = helper.replace(/\\/g, "/");
    }
    flags = `${args === "" ? "" : `${args} `}--credential_helper=${host}=${helper}`;
  }
}
if (flags !== "") {
  fs.appendFileSync(process.env.GITHUB_ENV, `BB_ARGS=${flags}\n`);
}
