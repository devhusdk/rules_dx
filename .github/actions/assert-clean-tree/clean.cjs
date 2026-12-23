"use strict";

const childProcess = require("node:child_process");
const process = require("node:process");

function fail(message) {
  process.stdout.write(`::error::${message}\n`);
  process.exit(1);
}

const path = process.env.INPUT_PATH || "";
if (path === "") {
  fail("assert-clean-tree needs a path");
}
const status = childProcess.spawnSync(
  "git",
  ["status", "--porcelain", "--untracked-files=all", "--", path],
  { encoding: "utf8" },
);
if (status.error || status.status !== 0) {
  fail(`git status of ${path} failed: ${status.error ? status.error.message : status.stderr.trim()}`);
}
const changed = status.stdout.trim();
if (changed !== "") {
  fail(`${path} changed:\n${changed}`);
}
