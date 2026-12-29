import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const tool = path.join(here, "../private/quality/bin/prettier.mjs");

const format = (name, source) => {
	const cwd = fs.mkdtempSync(path.join(process.env.TEST_TMPDIR, "prettier-"));
	fs.writeFileSync(path.join(cwd, name), source);
	const result = spawnSync(process.execPath, [tool, "--write", name], {
		cwd,
		encoding: "utf8",
	});
	return result.status === 0
		? fs.readFileSync(path.join(cwd, name), "utf8")
		: result.stderr;
};

const programs = {
	"a blank line after the tag": '#!/usr/bin/env php\n<?php\n\necho "hi";\n',
	"a declaration on the next line":
		"#!/usr/bin/env php\n<?php\ndeclare(strict_types=1);\n",
	"a statement on the tag's line": "#!/usr/bin/env php\n<?php echo 1;\n",
	"several statements":
		"#!/usr/bin/env php\n<?php\ndeclare(strict_types=1);\necho 1;\n",
	"blank lines around several statements":
		"#!/usr/bin/env php\n\n<?php\n\necho 1;\necho 2;\n",
};

test("formatting a PHP program keeps the lines under its shebang", () => {
	for (const [label, source] of Object.entries(programs)) {
		for (const name of ["tool", "tool.php"]) {
			assert.equal(format(name, source), source, `${label} in ${name}`);
		}
	}
});
