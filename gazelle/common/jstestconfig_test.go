package common

import (
	"reflect"
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestIsJSTestConfig(t *testing.T) {
	for _, name := range []string{"jest.config.js", "jest.config.ts", "jest.config.cjs", "vitest.config.mts", "vite.config.ts", "pkg/jest.config.mjs"} {
		if !IsJSTestConfig(name) {
			t.Errorf("IsJSTestConfig(%q) = false, want true", name)
		}
	}
	for _, name := range []string{"jest.config.json", "jest.setup.js", "config.js", "webpack.config.js", "my.jest.config.js", "jest.js"} {
		if IsJSTestConfig(name) {
			t.Errorf("IsJSTestConfig(%q) = true, want false", name)
		}
	}
}

func TestScanJSTestConfig(t *testing.T) {
	cases := []struct {
		name   string
		source string
		want   []string
	}{
		{"empty", "", nil},
		{"jestArray", "module.exports = { setupFiles: ['./a.js', \"./b\"] };\n", []string{"./a.js", "./b"}},
		{"afterEnv", "export default { setupFilesAfterEnv: ['@testing-library/jest-dom'] };\n", []string{"@testing-library/jest-dom"}},
		{"globalString", "export default { globalSetup: './gs.ts', globalTeardown: \"./gt.ts\" };\n", []string{"./gs.ts", "./gt.ts"}},
		{"quotedKey", "{ \"setupFiles\": [\"./a\"] }\n", []string{"./a"}},
		{"rootDir", "{ setupFiles: ['<rootDir>/setup/a.js'] }\n", []string{"./setup/a.js"}},
		{"otherToken", "{ setupFiles: ['<rootDir>/../<x>.js'] }\n", nil},
		{"vitestNested", "export default defineConfig({ test: { setupFiles: ['./vs.ts'], globalSetup: ['./g.ts'] } });\n", []string{"./vs.ts", "./g.ts"}},
		{"trailingComma", "{ setupFiles: [\n  './a', // first\n  './b',\n] }\n", []string{"./a", "./b"}},
		{"mixed", "{ setupFiles: ['./a', path.join(dir, './x'), x + './y', './y' + x, `./t`, ...rest, './b'] }\n", []string{"./a", "./b"}},
		{"dynamic", "{ setupFiles: files, globalSetup: resolve('./g') }\n", nil},
		{"memberKey", "config.setupFiles = ['./a'];\n", nil},
		{"memberLookup", "x = { a: cfg.setupFiles };\n", nil},
		{"serializers", "{ snapshotSerializers: ['enzyme-to-json/serializer'] }\n", []string{"enzyme-to-json/serializer"}},
		{"otherKeys", "{ testMatch: ['./a'], reporters: ['./r'] }\n", nil},
		{"inString", "const s = 'setupFiles: [\"./a\"]';\n", nil},
		{"inTemplate", "{ banner: `setupFiles: ['./no'] ${x ? `}` : '`'}`, setupFiles: ['./a'] }\n", []string{"./a"}},
		{"afterQuotesInRegex", "{ testRegex: [/[/'\"`]/], setupFiles: ['./a'] }\n", []string{"./a"}},
		{"afterDivision", "{ testTimeout: a / b, setupFiles: ['./a'] }\n", []string{"./a"}},
		{"valueInComment", "{ setupFiles /* c */: [/* './no', */ './a'] }\n", []string{"./a"}},
		{"cutShort", "{ globalSetup: './g', setupFiles: ['./a'", []string{"./g"}},
		{"inComment", "// setupFiles: ['./a']\n/* globalSetup: './g' */\n", nil},
		{"filesWithoutDot", "{ setupFiles: ['tests/setup.js', 'tests/other.js'], globalSetup: '<rootDir>/tests/setup.js' }\n", []string{"./tests/setup.js", "tests/other.js", "./tests/setup.js"}},
		{"empty string", "{ globalSetup: '' }\n", nil},
		{"files under a root", "{ root: 'src', test: { setupFiles: ['env.js', './env.js', '<rootDir>/env', 'tests/setup.js', 'jsdom', './b'] } }\n", []string{"./src/env.js", "./src/env.js", "./src/env", "./tests/setup.js", "jsdom", "./b"}},
		{"root after the files", "{ test: { globalSetup: 'env.js', root: './src/' } }\n", []string{"./src/env.js"}},
		{"computed root", "{ rootDir: path.resolve(__dirname, 'src'), globalSetup: './env.js' }\n", []string{"./src/env.js"}},
		{"URL root", "{ root: fileURLToPath(new URL('./src', import.meta.url)), test: { globalSetup: './env.js' } }\n", []string{"./src/env.js"}},
		{"root of the config", "{ root: __dirname, test: { globalSetup: 'env.js' } }\n", []string{"env.js"}},
		{"a root for each project", "{ projects: [{ root: 'src', setupFiles: ['env.js'] }, { root: 'lib', setupFiles: ['more.js'] }] }\n", []string{"./src/env.js", "./lib/more.js"}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			var got []string
			ScanJSTestConfig([]byte(tc.source), func(spec string) bool {
				return slices.Contains([]string{"tests/setup.js", "src/env.js", "lib/more.js"}, spec)
			}, func(s string) { got = append(got, s) })
			if !reflect.DeepEqual(got, tc.want) {
				t.Errorf("ScanJSTestConfig = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestParseSourceImportRefs(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{"pkg/env/node.ts": "", "env/root.ts": ""})
	c := cachedConfig(root)
	src := []byte("import { defineConfig } from 'vitest/config';\nexport default defineConfig({ test: { setupFiles: ['./setup.ts', 'env/node.ts', 'env/root.ts'] } });\n")
	want := []ImportRef{
		{Spec: "env/root.ts", Root: "env/root.ts"},
		{Spec: "./env/node.ts", Root: "pkg/env/node", ModuleExt: ".ts", Relative: true},
		{Spec: "./setup.ts", Root: "pkg/setup", ModuleExt: ".ts", Relative: true},
		{Spec: "vitest/config", Root: "vitest/config"},
	}
	if got := ParseSourceImportRefs(c, "vitest.config.ts", src, "pkg"); !reflect.DeepEqual(got, want) {
		t.Errorf("ParseSourceImportRefs = %+v, want %+v", got, want)
	}
	if got := ParseSourceImportRefs(c, "app.ts", src, "pkg"); !reflect.DeepEqual(got, want[3:]) {
		t.Errorf("ParseSourceImportRefs(app.ts) = %+v, want %+v", got, want[3:])
	}
}

func TestNewJestSetup(t *testing.T) {
	root := t.TempDir()
	if setup, err := NewJestSetup(language.GenerateArgs{Config: &config.Config{RepoRoot: t.TempDir()}, Rel: "app"}); setup != nil || err == nil {
		t.Fatalf("NewJestSetup without a root package.json = %v, %v, want a preflight message", setup, err)
	}
	writeFiles(t, root, map[string]string{
		"package.json":           `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`,
		"app/package.json":       `{"type": "module"}`,
		"app/jest.config.mjs":    "",
		"plain/jest.config.json": "{}",
	})
	c := cachedConfig(root)
	for _, tc := range []struct {
		pkg, config string
		esm         bool
	}{
		{"app", "jest.config.mjs", true},
		{"plain", "jest.config.json", false},
		{"other", "", false},
	} {
		setup, err := NewJestSetup(language.GenerateArgs{Config: c, Rel: tc.pkg})
		if err != nil {
			t.Fatalf("%s: NewJestSetup: %v", tc.pkg, err)
		}
		r := rule.NewRule("typescript_test", "t")
		setup.Apply(r)
		if r.Attr("node_modules") != nil || r.Attr("package_json") != nil {
			t.Errorf("%s: writes the defaults node_modules %q package_json %q", tc.pkg, r.AttrString("node_modules"), r.AttrString("package_json"))
		}
		if got := r.AttrString("config"); got != tc.config {
			t.Errorf("%s: config = %q, want %q", tc.pkg, got, tc.config)
		}
		if got := len(r.AttrStrings("node_options")) > 0; got != tc.esm {
			t.Errorf("%s: node_options set = %v, want %v", tc.pkg, got, tc.esm)
		}
	}
}
