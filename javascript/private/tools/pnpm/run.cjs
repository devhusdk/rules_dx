"use strict";
const { join } = require("node:path");
const { pathToFileURL } = require("node:url");

const root = join(process.env.JS_BINARY__RUNFILES, process.env.DX_PNPM);
const entry = join(root, require(join(root, "package.json")).bin.pnpm);
process.argv[1] = entry;
import(pathToFileURL(entry).href);
