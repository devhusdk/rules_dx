package dispatch

import (
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const isolatedConfig = "{\"compilerOptions\": {\"isolatedDeclarations\": true}}\n"

func TestNodeTests(t *testing.T) {
	type files = map[string]string
	const (
		jest     = `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`
		nodeTest = "import { test } from 'node:test';\ntest('a', () => {});\n"
		types    = `{"devDependencies": {"@types/node": "1"}}`
	)
	for _, l := range []struct{ lang, ext, compiled string }{
		{"javascript", ".js", ".js"},
		{"javascript", ".mjs", ".mjs"},
		{"typescript", ".ts", ".js"},
		{"typescript", ".mts", ".mjs"},
	} {
		kind, src, main := l.lang+"_test", "a.test"+l.ext, `"a.test`+l.compiled+`"`
		written := func(attrs string) string { return kind + "(\n    name = \"a_test\",\n    " + attrs + ",\n)\n" }
		with := func(more files) files {
			out := files{"../../tsconfig.json": "{}\n"}
			maps.Copy(out, more)
			return out
		}
		for _, tc := range []struct {
			name, build string
			steps       []fixture.Step
		}{
			{
				name: "follows its file without jest",
				steps: []fixture.Step{
					{Write: with(files{src: nodeTest, "b" + l.ext: "export {};\n"}), Want: files{"a_test": kind, "a_test.runner": `"node"`, "a_test.main": main, "a_test.srcs": `["` + src + `"]`}},
					{Want: files{"a_test": kind, "a_test.runner": `"node"`, "a_test.main": main}},
					{Remove: []string{src}, Want: files{"a_test": "", "b": l.lang + "_library"}},
				},
			},
			{
				name: "replaces the jest test of its file",
				steps: []fixture.Step{
					{Write: with(files{"../../package.json": jest, "package.json": `{"type": "module"}`, "jest.config.cjs": "module.exports = {};\n", src: "test('a', () => {});\n"}), Want: files{"a_test.runner": "", "a_test.config": `"jest.config.cjs"`, "a_test.node_options": `["--experimental-vm-modules"]`}},
					{Write: files{src: nodeTest}, Want: files{"a_test.runner": `"node"`, "a_test.main": main, "a_test.config": "", "a_test.node_options": ""}},
				},
			},
			{
				name:  "leaves a chosen jest runner",
				build: written(`srcs = ["` + src + `"], runner = "jest"`),
				steps: []fixture.Step{{Write: with(files{"../../package.json": jest, src: nodeTest}), Want: files{"a_test.runner": `"jest"`, "a_test.main": ""}}},
			},
			{
				name:  "leaves a jest test with its own settings",
				build: written(`srcs = ["` + src + `"], snapshots = True`),
				steps: []fixture.Step{{Write: with(files{"../../package.json": jest, src: nodeTest}), Want: files{"a_test.runner": "", "a_test.main": "", "a_test.snapshots": "True"}}},
			},
			{
				name:  "keeps what someone wrote",
				build: written(`srcs = ["` + src + `"], data = ["in.txt"], main = ` + main + `, runner = "node", tags = ["mine"]`),
				steps: []fixture.Step{
					{Write: with(files{"in.txt": "", src: nodeTest}), Want: files{"a_test.runner": `"node"`, "a_test.data": `["in.txt"]`, "a_test.tags": `["mine"]`}},
					{Write: files{src: "process.exit(0);\n"}, Want: files{"a_test.runner": `"node"`, "a_test.data": `["in.txt"]`}},
					{Remove: []string{src}, Want: files{"a_test": kind}},
				},
			},
			{
				name:  "keeps another main",
				build: written(`srcs = ["` + src + `"], main = "//tools:run.js", runner = "node"`),
				steps: []fixture.Step{{Write: with(files{src: nodeTest}), Want: files{"a_test.main": `"//tools:run.js"`}}},
			},
		} {
			t.Run(l.lang+l.ext+"/"+tc.name, func(t *testing.T) {
				fixture.Rerun(t, composedByName()[l.lang], tc.build, tc.steps...)
			})
		}
	}
	for _, tc := range []struct{ name, manifest, deps string }{
		{"node types", types, "    deps = [\":node_modules/@types/node\"],\n"},
		{"no node types", "{}\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "typescript_test(\n    name = \"a_test\",\n    srcs = [\"a.test.ts\"],\n    main = \"a.test.js\",\n    runner = \"node\",\n" + tc.deps + ")\n"
			step := fixture.Step{
				Write:    files{"../../tsconfig.json": isolatedConfig, "package.json": tc.manifest, "pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "a.test.ts": nodeTest},
				Resolved: build,
			}
			fixture.Rerun(t, composedByName()["typescript"], "", step)
			fixture.Rerun(t, composedByName()["typescript"], build, step)
		})
	}
}

func TestVitestConfigNodeTypes(t *testing.T) {
	const both = `{"devDependencies": {"@types/node": "1", "vite": "1", "vitest": "1"}}`
	for _, tc := range []struct{ name, module, manifest, deps string }{
		{"vitest", "vitest/config", both, "\n        \":node_modules/@types/node\",\n        \":node_modules/vitest\",\n    "},
		{"vite", "vite", both, "\n        \":node_modules/@types/node\",\n        \":node_modules/vite\",\n    "},
		{"no node types", "vitest/config", `{"devDependencies": {"vitest": "1"}}`, `":node_modules/vitest"`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := "typescript_library(\n    name = \"vitest_config\",\n    srcs = [\"vitest.config.ts\"],\n    visibility = [\"//visibility:public\"],\n    deps = [" + tc.deps + "],\n)\n"
			step := fixture.Step{
				Write: map[string]string{
					"../../tsconfig.json": isolatedConfig,
					"package.json":        tc.manifest,
					"pnpm-lock.yaml":      "lockfileVersion: '9.0'\n",
					"vitest.config.ts":    "import { defineConfig } from '" + tc.module + "';\n\nexport default defineConfig({});\n",
				},
				Resolved: build,
			}
			fixture.Rerun(t, composedByName()["typescript"], "", step)
			fixture.Rerun(t, composedByName()["typescript"], build, step)
		})
	}
}

func TestTestRunnerSelection(t *testing.T) {
	type files = map[string]string
	const (
		jest      = `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`
		vitest    = `{"devDependencies": {"vitest": "1"}}`
		both      = `{"devDependencies": {"jest-cli": "1", "jest-junit": "1", "vitest": "1"}}`
		plainTest = "test('a', () => {});\n"
		vitestRun = "import { test } from 'vitest';\n" + plainTest
		config    = "export default {};\n"
		lock      = "lockfileVersion: '9.0'\n"
		members   = "packages:\n  - 'pkg/*'\n"
		addJest   = `add "jest-cli" and "jest-junit" to devDependencies in package.json to run it with jest, or "vitest" to run it with vitest`
		addVitest = `add "vitest" to devDependencies in package.json`
	)
	for _, l := range []struct{ lang, ext string }{{"javascript", ".js"}, {"typescript", ".ts"}} {
		kind, library, src := l.lang+"_test", l.lang+"_library", "a.test"+l.ext
		vitestConfig, viteConfig := "vitest.config"+l.ext, "vite.config"+l.ext
		written := func(attrs string) string { return kind + "(\n    name = \"a_test\",\n    " + attrs + ",\n)\n" }
		with := func(manifest string, more files) files {
			out := files{"../../tsconfig.json": "{}\n", "../../package.json": manifest}
			maps.Copy(out, more)
			return out
		}
		member := func(root, manifest string, more files) files {
			out := with(root, more)
			maps.Copy(out, files{"../../pnpm-lock.yaml": lock, "../../pnpm-workspace.yaml": members, "package.json": manifest})
			return out
		}
		skipped := func(reason string) []string {
			return []string{"pkg/demo/" + src + " gets no generated test: " + reason}
		}
		for _, tc := range []struct {
			name, build string
			steps       []fixture.Step
		}{
			{
				name: "the only declared runner is vitest",
				steps: []fixture.Step{
					{Write: with(vitest, files{src: plainTest}), Want: files{"a_test": kind, "a_test.runner": `"vitest"`, "a_test.srcs": `["` + src + `"]`, "a_test.config": "", "a_test.node_modules": "", "a_test.package_json": ""}},
					{Want: files{"a_test": kind, "a_test.runner": `"vitest"`}},
					{Remove: []string{src}, Want: files{"a_test": ""}},
				},
			},
			{
				name:  "the only declared runner is jest",
				steps: []fixture.Step{{Write: with(jest, files{src: plainTest}), Want: files{"a_test": kind, "a_test.runner": ""}}},
			},
			{
				name: "a jest test moves to vitest",
				steps: []fixture.Step{
					{Write: member(jest, `{"type": "module"}`, files{"jest.config.cjs": "module.exports = {};\n", src: plainTest}), Want: files{"a_test.runner": "", "a_test.config": `"jest.config.cjs"`, "a_test.node_options": `["--experimental-vm-modules"]`}},
					{Write: files{"package.json": vitest, src: vitestRun}, Want: files{"a_test.runner": `"vitest"`, "a_test.config": "", "a_test.node_options": ""}},
				},
			},
			{
				name:  "a chosen jest runner stays",
				build: written(`srcs = ["` + src + `"], runner = "jest"`),
				steps: []fixture.Step{{Write: member(both, both, files{src: vitestRun}), Want: files{"a_test.runner": `"jest"`}}},
			},
			{
				name:  "a chosen vitest runner stays",
				build: written(`srcs = ["` + src + `"], runner = "vitest"`),
				steps: []fixture.Step{{Write: with(both, files{src: plainTest}), Want: files{"a_test.runner": `"vitest"`}}},
			},
			{
				name:  "a jest test with its own settings stays",
				build: written(`srcs = ["` + src + `"], snapshots = True`),
				steps: []fixture.Step{{Write: member(both, both, files{src: vitestRun}), Want: files{"a_test.runner": "", "a_test.snapshots": "True"}}},
			},
			{
				name:  "a vitest test someone wrote keeps its settings",
				build: written(`srcs = ["` + src + `"], config = "//tools:mine", runner = "vitest", tags = ["mine"]`),
				steps: []fixture.Step{
					{Write: with(vitest, files{src: plainTest, vitestConfig: config}), Want: files{"a_test.runner": `"vitest"`, "a_test.config": `"//tools:mine"`, "a_test.tags": `["mine"]`}},
					{Remove: []string{src}, Want: files{"a_test": kind}},
				},
			},
			{
				name: "with both declared the nearest config decides",
				steps: []fixture.Step{
					{Write: with(both, files{src: plainTest}), Want: files{"a_test.runner": ""}},
					{Write: files{"../" + vitestConfig: config}, Want: files{"a_test.runner": `"vitest"`, "a_test.config": `"//pkg:vitest_config"`}},
				},
			},
			{
				name:  "with both declared a nearer jest config wins",
				steps: []fixture.Step{{Write: with(both, files{src: plainTest, "../" + vitestConfig: config, "jest.config.cjs": "module.exports = {};\n"}), Want: files{"a_test.runner": "", "a_test.config": `"jest.config.cjs"`}}},
			},
			{
				name: "the config follows the files",
				steps: []fixture.Step{
					{Write: with(vitest, files{src: plainTest, viteConfig: config, "../" + vitestConfig: config}), Want: files{"a_test.config": `":vite_config"`, "vite_config": library}},
					{Write: files{vitestConfig: config}, Want: files{"a_test.config": `":vitest_config"`, "vitest_config": library}},
					{Remove: []string{vitestConfig, viteConfig}, Want: files{"a_test.config": `"//pkg:vitest_config"`}},
					{Remove: []string{"../" + vitestConfig}, Want: files{"a_test.config": "", "a_test.runner": `"vitest"`}},
				},
			},
			{
				name:  "the config library keeps its own name",
				build: library + "(\n    name = \"settings\",\n    srcs = [\"" + vitestConfig + "\"],\n)\n",
				steps: []fixture.Step{{Write: with(vitest, files{src: plainTest, vitestConfig: config}), Want: files{"a_test.config": `":settings"`}}},
			},
			{
				name: "a workspace member brings its own vitest",
				steps: []fixture.Step{
					{Write: member("{}", vitest, files{src: plainTest, "../../" + vitestConfig: config}), Want: files{"a_test.runner": `"vitest"`, "a_test.config": "", "a_test.node_modules": `"//pkg/demo:node_modules"`, "a_test.package_json": `"//pkg/demo:package_json"`}},
					{Write: files{"package.json": "{}", "../../package.json": vitest}, Want: files{"a_test.runner": `"vitest"`, "a_test.config": `"//:vitest_config"`, "a_test.node_modules": "", "a_test.package_json": ""}},
				},
			},
			{
				name: "a file that no declared runner can run gets a notice",
				steps: []fixture.Step{
					{Write: with("{}", files{src: plainTest, "b" + l.ext: config}), Want: files{"a_test": "", "b": library}, Skipped: skipped(addJest)},
					{Write: files{src: vitestRun}, Want: files{"a_test": "", "b": library}, Skipped: skipped(addVitest)},
					{Write: files{src: "import { test } from 'bun:test';\n"}, Want: files{"a_test": "", "b": library}, Skipped: skipped(`it imports "bun:test", and dx writes tests for jest, vitest and node:test; use one of those, or add "# gazelle:exclude ` + src + `"`)},
				},
			},
			{
				name: "a notice does not remove the test",
				steps: []fixture.Step{
					{Write: with(vitest, files{src: plainTest}), Want: files{"a_test.runner": `"vitest"`}},
					{Write: files{"../../package.json": "{}"}, Want: files{"a_test.runner": `"vitest"`}, Skipped: skipped(addVitest)},
				},
			},
			{
				name: "a playwright file gets a notice until a rule lists it",
				steps: []fixture.Step{
					{Write: with(vitest, files{src: "import { test } from '@playwright/test';\n"}), Want: files{"a_test": ""}, Skipped: skipped(map[string]string{
						"javascript": `it imports "@playwright/test", and dx writes tests for jest, vitest and node:test; use one of those, or add "# gazelle:exclude ` + src + `"`,
						"typescript": `it imports "@playwright/test": list it in the srcs of a typescript_playwright_test, which you write yourself`,
					}[l.lang])},
					{New: "typescript_playwright_test(\n    name = \"e2e_test\",\n    srcs = [\"" + src + "\"],\n    config = \"playwright.config.ts\",\n)\n", Want: files{"a_test": "", "e2e_test.srcs": `["` + src + `"]`}},
				},
			},
		} {
			t.Run(l.lang+"/"+tc.name, func(t *testing.T) {
				fixture.Rerun(t, composedByName()[l.lang], tc.build, tc.steps...)
			})
		}
	}
	generated := `npm_link_all_packages(name = "node_modules")

javascript_library(
    name = "package_json",
    srcs = ["package.json"],
    visibility = ["//visibility:public"],
)

javascript_test(
    name = "a_test",
    srcs = ["a.test.js"],
    data = [
        ":node_modules/@vitest/coverage-v8",
        ":node_modules/jsdom",
        ":node_modules/vitest",
    ],
    runner = "vitest",
)
`
	fixture.RerunAt(t, composedByName()["javascript"], "", "", fixture.Step{
		Write:    files{"package.json": `{"devDependencies": {"@vitest/coverage-v8": "1", "jsdom": "1", "vitest": "1"}}`, "pnpm-lock.yaml": lock, "a.test.js": vitestRun},
		Resolved: generated,
	}, fixture.Step{Resolved: generated})
}

func TestJavaScriptAndTypeScriptTargetsWithTheirOwnNames(t *testing.T) {
	type files = map[string]string
	const (
		tsconfig   = "../../tsconfig.json"
		workspace  = "../../package.json"
		jest       = `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`
		javascript = `load("@rules_dx//javascript:defs.bzl", "javascript_binary", "javascript_library", "javascript_test", "npm_package")

`
		typescript = `load("@rules_dx//typescript:defs.bzl", "npm_package", "typescript_bench", "typescript_binary", "typescript_library", "typescript_test")

`
	)
	target := func(kind, name, attrs string) string {
		return kind + "(\n    name = \"" + name + "\",\n    " + attrs + ",\n)\n"
	}
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
	}{
		{
			name: "a library keeps its files and a new file gets its own", lang: "javascript",
			build: javascript + target("javascript_library", "ui", `srcs = ["a.js", "b.js"]`),
			steps: []fixture.Step{
				{Write: files{"a.js": "export {};\n", "b.js": "export {};\n"}, Want: files{"ui.srcs": `["a.js","b.js"]`, "a": "", "b": ""}},
				{Write: files{"c.js": "export {};\n"}, Want: files{"ui.srcs": `["a.js","b.js"]`, "a": "", "c.srcs": `["c.js"]`}},
				{Remove: []string{"a.js", "b.js"}, Want: files{"ui": "", "c.srcs": `["c.js"]`}},
			},
		},
		{
			name: "a library of one file keeps its name", lang: "javascript",
			build: javascript + target("javascript_library", "ui", `srcs = ["a.js"]`),
			steps: []fixture.Step{
				{Write: files{"a.js": "export {};\n"}, Want: files{"ui.srcs": `["a.js"]`, "a": ""}},
				{Want: files{"ui.srcs": `["a.js"]`, "a": ""}},
			},
		},
		{
			name: "a program runs from the library that has it", lang: "javascript",
			build: javascript + target("javascript_library", "app", `srcs = ["main.js", "util.js"]`),
			steps: []fixture.Step{
				{Write: files{"main.js": "import \"./util.js\";\n", "util.js": "export {};\n"}, Want: files{"app.srcs": `["main.js","util.js"]`, "main_bin.data": `[":app"]`, "main_bin.main": `"main.js"`, "main": "", "util": ""}},
				{Want: files{"app.srcs": `["main.js","util.js"]`, "main_bin.data": `[":app"]`, "main": ""}},
			},
		},
		{
			name: "a test keeps its files", lang: "javascript",
			build: javascript + target("javascript_test", "suite", `srcs = ["a.test.js", "b.test.js"]`),
			steps: []fixture.Step{
				{Write: files{workspace: jest, "a.test.js": "test();\n", "b.test.js": "test();\n"}, Want: files{"suite.srcs": `["a.test.js","b.test.js"]`, "a_test": "", "b_test": ""}},
				{Remove: []string{"a.test.js", "b.test.js"}, Want: files{"suite": ""}},
			},
		},
		{
			name: "an npm package lists a library once", lang: "javascript",
			build: javascript + target("javascript_library", "ui", `srcs = ["a.js", "b.js"]`),
			steps: []fixture.Step{
				{
					Write: files{"../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.js": "export {};\n", "b.js": "export {};\n"},
					Want:  files{"pkg.srcs": `["package.json",":ui"]`},
				},
			},
		},
		{
			name: "an npm package lists every library that has a file", lang: "javascript",
			build: javascript + target("javascript_library", "one", `srcs = ["a.js", "util.js"]`) + target("javascript_library", "two", `srcs = ["b.js", "util.js"]`) +
				target("javascript_library", "three", `srcs = ["util.js"]`) + target("npm_package", "pkg", `srcs = ["package.json", ":one", ":two"]`),
			steps: []fixture.Step{
				{
					Write: files{"../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.js": "export {};\n", "b.js": "export {};\n", "util.js": "export {};\n"},
					Want:  files{"pkg.srcs": `["package.json",":one",":three",":two"]`, "util": ""},
				},
			},
		},
		{
			name: "an npm package lists every library that has a file", lang: "typescript",
			build: typescript + target("typescript_library", "one", `srcs = ["util.ts"]`) + target("typescript_library", "two", `srcs = ["util.ts"]`) +
				target("npm_package", "pkg", `srcs = ["package.json", ":one", ":two"]`),
			steps: []fixture.Step{
				{
					Write: files{tsconfig: "{}\n", "../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "util.ts": "export {};\n"},
					Want:  files{"pkg.srcs": `["package.json",":one",":two"]`, "util": ""},
				},
			},
		},
		{
			name: "a library keeps its files and a new file gets its own", lang: "typescript",
			build: typescript + target("typescript_library", "ui", `srcs = ["a.ts", "b.ts"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", "a.ts": "export {};\n", "b.ts": "export {};\n"}, Want: files{"ui.srcs": `["a.ts","b.ts"]`, "a": "", "b": ""}},
				{Write: files{"c.ts": "export {};\n"}, Want: files{"ui.srcs": `["a.ts","b.ts"]`, "a": "", "c.srcs": `["c.ts"]`}},
				{Remove: []string{"a.ts", "b.ts"}, Want: files{"ui": "", "c.srcs": `["c.ts"]`}},
			},
		},
		{
			name: "another target of ours holds the name of the file it lists", lang: "typescript",
			build: typescript + target("typescript_bench", "tool", `srcs = ["tool.ts"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", workspace: jest, "tool.ts": "export {};\n", "other.ts": "export {};\n"}, Want: files{"tool": "typescript_bench", "tool.srcs": `["tool.ts"]`, "other": "typescript_library"}},
			},
		},
		{
			name: "a test of a web framework keeps its file", lang: "javascript",
			build: "load(\"@rules_dx//vue:defs.bzl\", \"vue_test\")\n\n" + target("vue_test", "greets", `srcs = ["Hello.test.js"], node_modules = "//:node_modules"`),
			steps: []fixture.Step{
				{Write: files{workspace: jest, "Hello.test.js": "test(\"greets\", () => {});\n", "other.js": "export {};\n"}, Want: files{"greets": "vue_test", "Hello_test": "", "other": "javascript_library"}},
			},
		},
		{
			name: "a declaration that a rule builds needs no dep", lang: "typescript",
			build: "genrule(\n    name = \"made\",\n    outs = [\"made.d.ts\"],\n)\n\n" + typescript + target("typescript_library", "app", `srcs = ["app.ts"], declaration_srcs = [":made"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", "app.ts": "import type { A } from \"./made\";\nexport type B = A;\n"}, Want: files{"app": "typescript_library", "app.deps": ""}},
			},
		},
		{
			name: "a library keeps its declarations", lang: "typescript",
			build: typescript + target("typescript_library", "types", `declaration_srcs = ["a.d.ts", "b.d.ts"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", "a.d.ts": "export {};\n", "b.d.ts": "export {};\n"}, Want: files{"types.declaration_srcs": `["a.d.ts","b.d.ts"]`, "a": "", "b": ""}},
				{Want: files{"types.declaration_srcs": `["a.d.ts","b.d.ts"]`, "a": "", "b": ""}},
			},
		},
		{
			name: "a program runs from the library that has it", lang: "typescript",
			build: typescript + target("typescript_library", "app", `srcs = ["main.ts", "util.ts"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", "main.ts": "import \"./util\";\n", "util.ts": "export {};\n"}, Want: files{"app.srcs": `["main.ts","util.ts"]`, "main_bin.library": `":app"`, "main_bin.main": `"main.ts"`, "main": "", "util": ""}},
				{Want: files{"app.srcs": `["main.ts","util.ts"]`, "main_bin.library": `":app"`, "main": ""}},
			},
		},
		{
			name: "a test keeps its files and the helper it compiles", lang: "typescript",
			build: typescript + target("typescript_test", "suite", `srcs = ["a.test.ts", "helper.ts"]`),
			steps: []fixture.Step{
				{Write: files{tsconfig: "{}\n", workspace: jest, "a.test.ts": "import \"./helper\";\n", "helper.ts": "export {};\n"}, Want: files{"suite.srcs": `["a.test.ts","helper.ts"]`, "a_test": "", "helper": ""}},
				{
					Write: files{"use.ts": "import \"./helper\";\n"}, Want: files{"suite.srcs": `["a.test.ts","helper.ts"]`, "helper": "", "use": "typescript_library"},
					Refused: []string{compiledBy("use", "helper", "typescript_test", "suite")},
				},
			},
		},
	} {
		t.Run(tc.lang+": "+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}

func TestDepsOfJavaScriptAndTypeScriptTargetsWithTheirOwnNames(t *testing.T) {
	const (
		javascript = `load("@rules_dx//javascript:defs.bzl", "javascript_library", "javascript_test")

javascript_library(
    name = "core",
    srcs = ["core.js"],
    visibility = ["//visibility:public"],
)

javascript_library(
    name = "extra",
    srcs = ["extra.js"],
    visibility = ["//visibility:public"],
)

`
		typescript = `load("@rules_dx//typescript:defs.bzl", "typescript_library")

typescript_library(
    name = "core",
    srcs = ["core.ts"],
    visibility = ["//visibility:public"],
)

typescript_library(
    name = "extra",
    srcs = ["extra.ts"],
    visibility = ["//visibility:public"],
)

`
		library  = "_library(\n    name = \"ui\",\n    srcs = [\n        \"a.%s\",\n        \"b.%s\",\n    ],\n    visibility = [\"//visibility:public\"],\n"
		suite    = "javascript_test(\n    name = \"suite\",\n    srcs = [\n        \"a.test.js\",\n        \"b.test.js\",\n    ],\n"
		unneeded = `_library "ui" in pkg/demo/BUILD.bazel lists :extra in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`
	)
	one := func(attr string) string { return "    " + attr + " = [\":core\"],\n" }
	two := func(attr string) string {
		return "    " + attr + " = [\n        \":core\",\n        \":extra\",\n    ],\n"
	}
	jsLibrary := javascript + "javascript" + strings.ReplaceAll(library, "%s", "js")
	tsLibrary := typescript + "typescript" + strings.ReplaceAll(library, "%s", "ts")
	jsFiles := map[string]string{"core.js": "export {};\n", "extra.js": "export {};\n", "a.js": "import \"./b.js\";\nimport \"./core.js\";\n", "b.js": "export {};\n"}
	tsFiles := map[string]string{"../../tsconfig.json": isolatedConfig, "core.ts": "export {};\n", "extra.ts": "export {};\n", "a.ts": "import \"./b\";\nimport \"./core\";\n", "b.ts": "export {};\n"}
	testFiles := map[string]string{"../../package.json": `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`, "core.js": "export {};\n", "extra.js": "export {};\n", "a.test.js": "import \"./core.js\";\n", "b.test.js": "test();\n"}
	type depsCase struct {
		name, lang, build, deps string
		files                   map[string]string
		want, dropped           string
		notices, refused        []string
	}
	cases := []depsCase{
		{name: "missing", lang: "javascript", build: jsLibrary, files: jsFiles, want: one("deps"), dropped: one("deps")},
		{name: "unneeded", lang: "javascript", build: jsLibrary, files: jsFiles, deps: two("deps"), want: two("deps"), dropped: one("deps"), notices: []string{"javascript" + unneeded}},
		{name: "missing in a test", lang: "javascript", build: javascript + suite, files: testFiles, want: one("data"), dropped: one("data")},
		{name: "data a test may read", lang: "javascript", build: javascript + suite, files: testFiles, deps: two("data"), want: two("data"), dropped: two("data")},
		{name: "missing", lang: "typescript", build: tsLibrary, files: tsFiles, want: one("deps"), dropped: one("deps")},
		{name: "unneeded", lang: "typescript", build: tsLibrary, files: tsFiles, deps: two("deps"), want: two("deps"), dropped: one("deps"), notices: []string{"typescript" + unneeded}},
	}
	for name, source := range map[string]string{
		"a reference path":             "/// <reference path=\"./core.ts\" />\n",
		"a reference path without ./":  "/// <reference path=\"core.ts\" />\n",
		"a template literal import":    "import(`./core.js`);\n",
		"a URL":                        "new URL(\"./core.js\", import.meta.url);\n",
		"a URL with a query":           "new URL(\"./core.js?worker\", import.meta.url);\n",
		"require.resolve":              "require.resolve(\"./core.js\");\n",
		"a JSDoc type":                 "/** @type {import(\"./core.js\").Core} */\nlet core;\n",
		"a path alias in a JSDoc type": "/** @type {import(\"@demo/core\").Core} */\nlet core;\n",
		"a path in a variable":         "const file = \"../demo/core.js\";\n",
	} {
		aliases := `{"compilerOptions": {"paths": {"@demo/*": ["./*"]}}}`
		cases = append(cases,
			depsCase{
				name: "named by " + name, lang: "javascript", build: jsLibrary, deps: two("deps"), want: two("deps"), dropped: one("deps"), notices: []string{"javascript" + unneeded},
				files: map[string]string{"../../tsconfig.json": "{}\n", "jsconfig.json": aliases, "core.js": "export {};\n", "extra.js": "export {};\n", "a.js": source, "b.js": "export {};\n"},
			},
			depsCase{
				name: "named by " + name, lang: "typescript", build: tsLibrary, deps: two("deps"), want: two("deps"), dropped: one("deps"), notices: []string{"typescript" + unneeded},
				files: map[string]string{"../../tsconfig.json": isolatedConfig, "jsconfig.json": aliases, "core.ts": "export {};\n", "extra.ts": "export {};\n", "a.ts": source, "b.ts": "export {};\n"},
			})
	}
	for _, source := range []string{
		"import(name);\n", "require(name);\n", "require.resolve(name);\n", "import.meta.resolve(name);\n", "new URL(name, import.meta.url);\n",
		"import(`${name}.js`);\n", "import(\"./\" + name);\n", "import.meta.glob(\"./*.js\");\n",
		"require.context(\"./locales\", true);\n", "import.meta.webpackContext(\"./locales\");\n", "import.meta.glob(\"/pkg/demo/{core,extra}.js\");\n",
		"import.meta.glob(\"/src/*.js\");\n", "import.meta.glob(\"@demo/*.js\");\n", "import.meta.glob([\"/src/*.js\", \"!/src/a.js\"]);\n",
		"const pages = \"@demo/*.js\";\nload(pages);\n", "const pages = `/src/**/*.js`;\nload(pages);\n",
	} {
		cases = append(cases, depsCase{
			name: "computed by " + strings.TrimSpace(source), lang: "javascript", build: jsLibrary, deps: two("deps"), want: two("deps"), dropped: two("deps"),
			files: map[string]string{"core.js": "export {};\n", "extra.js": "export {};\n", "a.js": source, "b.js": "export {};\n"},
		})
	}
	for _, source := range []string{
		"(require as any).context(\"./locales\");\n", "import.meta.glob<Page>(\"/src/*.ts\");\n", "const pages: string = \"@demo/*.ts\";\nload(pages);\n",
	} {
		cases = append(cases, depsCase{
			name: "computed by " + strings.TrimSpace(source), lang: "typescript", build: tsLibrary, deps: two("deps"), want: two("deps"), dropped: two("deps"),
			files: map[string]string{"../../tsconfig.json": isolatedConfig, "core.ts": "export {};\n", "extra.ts": "export {};\n", "a.ts": source, "b.ts": "export {};\n"},
		})
	}
	holder := func(lang, ext string) string {
		return lang + "_library(\n    name = \"a\",\n    srcs = [\"a." + ext + "\"],\n    visibility = [\"//visibility:public\"],\n    deps = [\":core\"],\n)\n\n"
	}
	eslint := javascript + "javascript" + strings.NewReplacer("a.%s", "b.js", "b.%s", "eslint.config.mjs").Replace(library)
	configured := func(source string) map[string]string {
		return map[string]string{
			"core.js": "export {};\n", "extra.js": "export {};\n", "b.js": "export {};\n", "eslint.config.mjs": source,
			"../../.gitignore": "/eslint.config.mjs\n", "../../eslint.config.mjs": "import \"./.cache/dx/config/eslint/base.mjs\";\n",
		}
	}
	held, both := "    deps = [\":a\"],\n", "    deps = [\n        \":a\",\n        \":core\",\n    ],\n"
	cases = append(cases,
		depsCase{
			name: "a library that holds a file of this one", lang: "javascript", build: javascript + holder("javascript", "js") + "javascript" + strings.ReplaceAll(library, "%s", "js"),
			files: map[string]string{"core.js": "export {};\n", "extra.js": "export {};\n", "a.js": "import \"./core.js\";\n", "b.js": "export {};\n"}, deps: held, want: held, dropped: held,
		},
		depsCase{
			name: "a library that holds a file of this one", lang: "typescript", build: typescript + holder("typescript", "ts") + "typescript" + strings.ReplaceAll(library, "%s", "ts"),
			files: map[string]string{"../../tsconfig.json": isolatedConfig, "core.ts": "export {};\n", "extra.ts": "export {};\n", "a.ts": "import \"./core\";\n", "b.ts": "export {};\n"}, deps: held, want: both, dropped: both,
		},
		depsCase{
			name: "plugins the shipped eslint config brings", lang: "javascript", build: eslint, want: one("deps"), dropped: one("deps"),
			files: configured("import globals from \"globals\";\nimport { defineConfig } from \"eslint/config\";\nimport vue from \"eslint-plugin-vue\";\nimport \"./core.js\";\nexport default [globals, defineConfig, vue];\n"),
		},
		depsCase{
			name: "missing beside the synced base", lang: "javascript", build: eslint, want: one("deps"), dropped: one("deps"),
			files: configured("import \"../../.cache/dx/config/eslint/base.mjs\";\nimport \"./core.js\";\n"),
		},
		depsCase{
			name: "unneeded beside the synced base", lang: "javascript", build: eslint, deps: two("deps"), want: two("deps"), dropped: one("deps"), notices: []string{"javascript" + unneeded},
			files: configured("import \"../../.cache/dx/config/eslint/base.mjs\";\nimport \"./core.js\";\n"),
		},
		depsCase{
			name: "missing beside the config that sync writes", lang: "javascript", build: eslint, want: one("deps"), dropped: one("deps"),
			files: configured("import \"../../eslint.config.mjs\";\nimport \"./core.js\";\n"),
		},
		depsCase{
			name: "missing, and it reaches the synced base", lang: "javascript", build: jsLibrary, want: one("deps"), dropped: one("deps"),
			files: map[string]string{"core.js": "import \"../../.cache/dx/config/eslint/base.mjs\";\n", "extra.js": "export {};\n", "a.js": "import \"./core.js\";\n", "b.js": "export {};\n"},
		},
		depsCase{
			name: "unresolved beside the config that sync writes", lang: "javascript", build: eslint, deps: one("deps"), want: one("deps"), dropped: one("deps"),
			files:   configured("import \"../../eslint.config.mjs\";\nimport \"./core.js\";\nimport \"./gone.js\";\n"),
			refused: []string{`javascript: //pkg/demo:ui: unresolved import "pkg/demo/gone"; add a local one-source library or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index, and also search TypeScript targets); or add "# gazelle:dx_ignore_import javascript pkg/demo/gone" to pkg/demo/BUILD.bazel`},
		},
	)
	for _, tc := range cases {
		for _, drop := range []bool{false, true} {
			name := tc.lang + ": " + tc.name
			if drop {
				name += ", drop"
			}
			t.Run(name, func(t *testing.T) {
				want, notices := tc.want, slices.Concat(tc.notices, tc.refused)
				if drop {
					t.Setenv(common.EnvDropDeps, "1")
					want, notices = tc.dropped, tc.refused
				}
				fixture.Rerun(t, composedByName()[tc.lang], tc.build+tc.deps+")\n", fixture.Step{
					Write: tc.files, Resolved: tc.build + want + ")\n", Notices: notices,
				})
			})
		}
	}
}

func TestJavaScriptTestKeepsTheDataItReads(t *testing.T) {
	library := func(name string) string {
		return "javascript_library(\n    name = \"" + name + "\",\n    srcs = [\"" + name + ".js\"],\n    visibility = [\"//visibility:public\"],\n)\n\n"
	}
	build := `load("@rules_dx//javascript:defs.bzl", "javascript_library", "javascript_test")

genrule(
    name = "site",
    outs = ["site.html"],
    cmd = "touch $@",
)

` + library("used") + library("old") + `javascript_test(
    name = "app_test",
    srcs = ["app.test.js"],
    data = [
`
	fixture.Rerun(t, composedByName()["javascript"], build+`        "golden.json",
        "gone.json",
        ":old",
        ":site",
        "//:node_modules/gone",
        "//:node_modules/jest-junit",
    ],
)
`, fixture.Step{
		Write: map[string]string{
			"../../package.json": `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`,
			"golden.json":        "{}\n", "used.js": "export {};\n", "old.js": "export {};\n", "app.test.js": "import \"./used.js\";\n",
		},
		Resolved: build + `        "golden.json",
        ":site",
        ":used",
        "//:node_modules/jest-junit",
    ],
)
`,
	})
}

func TestProgramInTwoLibrariesOfOtherNames(t *testing.T) {
	for _, tc := range []struct{ lang, kind, main string }{
		{"javascript", "javascript_library", "main.js"},
		{"typescript", "typescript_library", "main.ts"},
	} {
		t.Run(tc.lang, func(t *testing.T) {
			library := func(name string) string {
				return tc.kind + "(\n    name = \"" + name + "\",\n    srcs = [\"" + tc.main + "\"],\n)\n"
			}
			lang := composedByName()[tc.lang]()
			args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/" + tc.main: "export {};\n", "pkg/demo/tsconfig.json": "{}\n"}, []string{tc.main, "tsconfig.json"})
			file, err := rule.LoadData("BUILD.bazel", args.Rel, []byte("load(\"@rules_dx//"+tc.lang+":defs.bzl\", \""+tc.kind+"\")\n\n"+library("one")+"\n"+library("two")))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang.GenerateRules(args)
			fixture.WantRefusal(t, fixture.Refusal(t, lang), tc.lang+": pkg/demo: "+tc.main+" is in "+tc.kind+" targets one, two, and none is named main; keep it in one, or give one that name")
		})
	}
}
