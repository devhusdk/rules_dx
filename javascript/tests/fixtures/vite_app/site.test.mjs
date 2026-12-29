import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const site = path.join(path.dirname(fileURLToPath(import.meta.url)), "site");
const html = fs.readFileSync(path.join(site, "index.html"), "utf8");

function linked(pattern) {
	const match = pattern.exec(html);
	return fs.readFileSync(path.join(site, match[1]), "utf8");
}

test("bundles the modules of another package into the linked chunk", () => {
	const chunk = linked(/<script type="module"[^>]*src="\/([^"]+\.js)"/);
	assert.match(chunk, /Hello from/);
});

test("bundles the imported style sheet", () => {
	const sheet = linked(/<link rel="stylesheet"[^>]*href="\/([^"]+\.css)"/);
	assert.match(sheet, /margin/);
});
