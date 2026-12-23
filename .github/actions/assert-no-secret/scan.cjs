"use strict";

const fs = require("node:fs");
const process = require("node:process");
const zlib = require("node:zlib");

function fail(message) {
  process.stdout.write(`::error::${message}\n`);
  process.exit(1);
}

const root = process.env.INPUT_PATH || "";
const needles = [];
if (process.env.BUILDBUDDY_API_KEY) {
  needles.push(Buffer.from(process.env.BUILDBUDDY_API_KEY));
}
const header = process.env.REMOTE_CACHE_HEADER;
if (header) {
  const at = header.indexOf("=");
  const value = at < 0 ? "" : header.slice(at + 1);
  if (value === "") {
    fail("REMOTE_CACHE_HEADER has no value to scan for");
  }
  needles.push(Buffer.from(value));
}
if (needles.length === 0) {
  process.exit(0);
}

try {
  fs.statSync(root);
} catch (error) {
  if (error.code === "ENOENT" || error.code === "ENOTDIR") {
    process.exit(0);
  }
  fail(`scan of ${root} failed`);
}

const seen = new Set();
const gzipMagic = Buffer.from("1f8b", "hex");
const zstdMagic = Buffer.from("28b52ffd", "hex");

function holdsSecret(path) {
  const real = fs.realpathSync(path);
  const info = fs.statSync(path);
  if (info.isDirectory()) {
    if (seen.has(real)) {
      return false;
    }
    seen.add(real);
    return fs.readdirSync(path).some((name) => holdsSecret(`${path}/${name}`));
  }
  if (!info.isFile()) {
    return false;
  }
  const raw = fs.readFileSync(path);
  return [raw, ...unpacked(raw)].some((content) => needles.some((needle) => content.includes(needle)));
}

function unpacked(raw) {
  const starts = (magic) => raw.subarray(0, magic.length).equals(magic);
  try {
    if (starts(gzipMagic)) {
      return [zlib.gunzipSync(raw, { finishFlush: zlib.constants.Z_SYNC_FLUSH })];
    }
    if (starts(zstdMagic)) {
      return [zlib.zstdDecompressSync(raw)];
    }
  } catch {
    return [];
  }
  return [];
}

let found;
try {
  found = holdsSecret(root);
} catch {
  fail(`scan of ${root} failed`);
}
if (found) {
  fail(`${root} holds a remote cache secret`);
}
