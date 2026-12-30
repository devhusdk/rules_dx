package common

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"

	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func writeFiles(t *testing.T, root string, files map[string]string) {
	t.Helper()
	for name, content := range files {
		p := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
}

func candidatesFor(t *testing.T, root, rel, spec string) string {
	t.Helper()
	paths, found, err := LoadTSPaths(&config.Config{RepoRoot: root}, rel)
	if err != nil || !found {
		t.Fatalf("LoadTSPaths(%q) = found %v, err %v", rel, found, err)
	}
	return strings.Join(paths.Candidates(spec), ",")
}

func TestLoadTSPaths(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"str/tsconfig.json":  `{"extends": "./base", "compilerOptions": {}}`,
		"str/base.json":      `{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
		"arr/tsconfig.json":  `{"extends": ["./a.json", "./b.json"]}`,
		"arr/a.json":         `{"compilerOptions": {"paths": {"@/*": ["./a/*"]}, "baseUrl": "."}}`,
		"arr/b.json":         `{"compilerOptions": {"paths": {"@/*": ["./b/*"]}}}`,
		"pkg/tsconfig.json":  `{"extends": "@tsconfig/missing", "compilerOptions": {"paths": {"x": ["./x.ts"]}}}`,
		"node/tsconfig.json": `{"extends": "@tsconfig/base", "compilerOptions": {}}`,
		"node_modules/@tsconfig/base/tsconfig.json": `{"compilerOptions": {"paths": {"n": ["${configDir}/n.ts"]}}}`,
		"missing/tsconfig.json":                     `{"extends": "./nope"}`,
		"cycle/tsconfig.json":                       `{"extends": "./other.json"}`,
		"cycle/other.json":                          `{"extends": "./tsconfig.json"}`,
		"jsonc/tsconfig.json":                       "{\n  // comment\n  \"compilerOptions\": { /* block */ \"paths\": {\"a//b\": [\"./c\",],},\n},\n}\n",
		"js/jsconfig.json":                          `{"compilerOptions": {"paths": {"~/*": ["./*"]}}}`,
		"cd/tsconfig.json":                          `{"extends": "../shared/base.json"}`,
		"shared/base.json":                          `{"compilerOptions": {"paths": {"@/*": ["${configDir}/src/*"]}}}`,
		"esc/tsconfig.json":                         `{"compilerOptions": {"paths": {"out/*": ["../../*", "/abs/*"], "in/*": ["./*"]}}}`,
		"mix/tsconfig.json":                         `{"extends": "./base.json", "compilerOptions": {"paths": {"@/*": ["./*"]}}}`,
		"mix/base.json":                             `{"compilerOptions": {"baseUrl": "./root"}}`,
		"bom/tsconfig.json":                         "\ufeff" + `{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
		"bomext/tsconfig.json":                      `{"extends": "./base.json"}`,
		"bomext/base.json":                          "\ufeff" + `{"compilerOptions": {"paths": {"@/*": ["./lib/*"]}}}`,
		"broken/tsconfig.json":                      `{"compilerOptions": `,
		"number/tsconfig.json":                      `{"extends": 1}`,
		"blank/tsconfig.json":                       `{"extends": ""}`,
		"kit/.gitignore":                            "/.svelte-kit\n",
		"kit/tsconfig.json":                         `{"extends": "./.svelte-kit/tsconfig.json"}`,
		"kitown/.gitignore":                         "/.svelte-kit\n",
		"kitown/tsconfig.json":                      `{"extends": "./.svelte-kit/tsconfig.json", "compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
		"kitmade/.gitignore":                        "/.svelte-kit\n",
		"kitmade/.svelte-kit/tsconfig.json":         `{"compilerOptions": {"paths": {"$lib/*": ["../lib/*"]}}}`,
		"kitmade/tsconfig.json":                     `{"extends": "./.svelte-kit/tsconfig.json"}`,
		"kitopen/tsconfig.json":                     `{"extends": "./.svelte-kit/tsconfig.json"}`,
		"kitkept/.gitignore":                        "/.svelte-kit/*\n!/.svelte-kit/tsconfig.json\n",
		"kitkept/tsconfig.json":                     `{"extends": "./.svelte-kit/tsconfig.json"}`,
		"generated/.gitignore":                      "/made.json\n",
		"generated/tsconfig.json":                   `{"extends": "./made", "compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
	})
	for _, tc := range []struct{ rel, spec, want string }{
		{"str", "@/x", "str/src/x"},
		{"arr", "@/x", "arr/b/x,arr/@/x"},
		{"pkg", "x", "pkg/x.ts"},
		{"node", "n", "node/n.ts"},
		{"jsonc", "a//b", "jsonc/c"},
		{"js", "~/lib", "js/lib"},
		{"cd", "@/y", "cd/src/y"},
		{"esc", "out/z", ""},
		{"esc", "in/../../z", ""},
		{"mix", "@/m", "mix/root/m,mix/root/@/m"},
		{"bom", "@/x", "bom/src/x"},
		{"bomext", "@/x", "bomext/lib/x"},
		{"kit", "$lib", "kit/src/lib"},
		{"kit", "$lib/api.js", "kit/src/lib/api.js"},
		{"kitown", "@/x", "kitown/src/x"},
		{"kitown", "$lib/x", ""},
		{"kitmade", "$lib/x", "kitmade/lib/x"},
		{"generated", "@/x", "generated/src/x"},
		{"generated", "$lib/x", ""},
	} {
		if got := candidatesFor(t, root, tc.rel, tc.spec); got != tc.want {
			t.Errorf("%s %q = %q, want %q", tc.rel, tc.spec, got, tc.want)
		}
	}
	for _, rel := range []string{"missing", "cycle", "broken", "number", "blank", "kitopen", "kitkept"} {
		if _, found, err := LoadTSPaths(&config.Config{RepoRoot: root}, rel); err == nil || !found {
			t.Errorf("%s: found %v, err %v; want an error", rel, found, err)
		} else if !strings.HasPrefix(err.Error(), "tsconfig: //"+rel+"/tsconfig.json: ") {
			t.Errorf("%s: error %q", rel, err)
		} else if strings.Count(err.Error(), "//"+rel+"/tsconfig.json: ") != 1 {
			t.Errorf("%s: file named twice in %q", rel, err)
		}
	}
	if _, found, err := LoadTSPaths(&config.Config{RepoRoot: root}, "none"); found || err != nil {
		t.Errorf("none: found %v, err %v", found, err)
	}
}

func TestTSPathsCandidates(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"tsconfig.json": `{"compilerOptions": {"paths": {
			"@/*": ["./src/*", "./gen/*"],
			"@/deep/*": ["./deep/*"],
			"~utils": ["./lib/utils.ts"],
			"*.css": ["./styles/*.css"]
		}}}`,
		"base/tsconfig.json": `{"compilerOptions": {"baseUrl": "./src"}}`,
	})
	for _, tc := range []struct{ rel, spec, want string }{
		{"", "@/a", "src/a,gen/a"},
		{"", "@/deep/b", "deep/b"},
		{"", "~utils", "lib/utils.ts"},
		{"", "~utils/x", ""},
		{"", "app.css", "styles/app.css"},
		{"", "react", ""},
		{"base", "lib/x", "base/src/lib/x"},
	} {
		if got := candidatesFor(t, root, tc.rel, tc.spec); got != tc.want {
			t.Errorf("%s %q = %q, want %q", tc.rel, tc.spec, got, tc.want)
		}
	}
	var none *TSPaths
	if got := none.Candidates("x"); got != nil {
		t.Errorf("nil candidates = %v", got)
	}
}

type jsFakeResolver struct{}

func (jsFakeResolver) Name() string { return "js" }
func (jsFakeResolver) Imports(_ *config.Config, r *rule.Rule, _ *rule.File) []resolve.ImportSpec {
	var out []resolve.ImportSpec
	for _, imp := range r.AttrStrings("imps") {
		out = append(out, resolve.ImportSpec{Lang: "js", Imp: imp})
	}
	return out
}
func (jsFakeResolver) Embeds(*rule.Rule, label.Label) []label.Label { return nil }
func (jsFakeResolver) Resolve(*config.Config, *resolve.RuleIndex, *repo.RemoteCache, *rule.Rule, any, label.Label) {
}

func TestJSFindTSPaths(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"tsconfig.json": `{"compilerOptions": {"paths": {"@/*": ["./*"], "~types": ["./types/api.d.ts"], "util": ["./lib/util.ts"]}}}`,
		"lib/logo.svg":  "<svg/>",
		"lib/Card.vue":  "",
		"lib/loose.ts":  "",
		"lib/plain":     "",
	})
	cfg := resolveConfig(t, root, "# gazelle:resolve js @/mapped //third_party:mapped\n# gazelle:resolve js other/x //third_party:cand\n")
	if err := ConfigureTSPaths(cfg, ""); err != nil {
		t.Fatal(err)
	}
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return jsFakeResolver{} })
	for _, entry := range [][3]string{
		{"lib", "util", "lib/util"},
		{"lib/components", "index", "lib/components/index"},
		{"types", "api", "types/api"},
		{"mapped", "mapped", "mapped"},
		{"pkg", "pkg", "pkg"},
		{"react", "index", "react/index"},
	} {
		r := rule.NewRule("js_library", entry[1])
		r.SetAttr("imps", []string{entry[2]})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry[0], "BUILD.bazel"), entry[0]))
	}
	index.Finish()
	for _, tc := range []struct {
		name  string
		local bool
		want  string
	}{
		{"@/lib/util", false, "//lib:util lib/util"},
		{"@/lib/util.ts", false, "//lib:util lib/util"},
		{"@/lib/components", false, "//lib/components:index lib/components/index"},
		{"~types", false, "//types:api types/api"},
		{"@/mapped", false, "override //third_party:mapped @/mapped"},
		{"@/other/x", false, "override //third_party:cand other/x"},
		{"pkg", false, "//pkg pkg"},
		{"react", false, "none react"},
		{"@/react", false, "//react:index react/index"},
		{"react", true, "//react:index react/index"},
		{"@/missing", false, "none @/missing"},
		{"@/lib/logo.svg", false, "asset lib/logo.svg"},
		{"@/lib/logo.svg?url", false, "asset lib/logo.svg?url"},
		{"@/lib/Card.vue", false, "asset lib/Card.vue"},
		{"@/lib/gone.svg", false, "none @/lib/gone.svg"},
		{"@/lib/loose.ts", false, "none @/lib/loose.ts"},
		{"@/lib/plain", false, "none @/lib/plain"},
		{"lib/util", true, "//lib:util lib/util"},
		{"@/lib/util", true, "none @/lib/util"},
	} {
		found := JSFind("js")(cfg, index, ImportRef{Root: tc.name, Relative: tc.local})
		var got string
		switch {
		case found.HasOverride:
			got = "override " + found.Override.String() + " " + found.Matched
		case len(found.Matches) == 1:
			got = found.Matches[0].Label.String() + " " + found.Matched
		case found.Asset:
			got = "asset " + found.Matched
		default:
			got = "none " + found.Matched
		}
		if got != tc.want {
			t.Errorf("%q local=%v = %q, want %q", tc.name, tc.local, got, tc.want)
		}
	}
}

func TestJSFindSubpathImports(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"package.json": `{"imports": {"#lib": "./src/index.js", "#lib/*": "./src/*", "#code/*.js": "./src/*.ts",
			"#native": {"browser": "native-dep", "default": "./src/util.js"}, "#dep": "@scope/dep", "#out": "../out.js"}}`,
		"src/logo.svg": "<svg/>",
	})
	cfg := resolveConfig(t, root, "")
	if err := ConfigureTSPaths(cfg, ""); err != nil {
		t.Fatal(err)
	}
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return jsFakeResolver{} })
	for _, name := range []string{"index", "util"} {
		r := rule.NewRule("js_library", name)
		r.SetAttr("imps", []string{"src/" + name})
		index.AddRule(config.New(), r, rule.EmptyFile("src/BUILD.bazel", "src"))
	}
	index.Finish()
	for _, tc := range []struct{ name, ext, want string }{
		{"#lib", "", "//src:index with //:package_json"},
		{"#lib/util", ".js", "//src:util with //:package_json"},
		{"#code/util", ".js", "//src:util with //:package_json"},
		{"#native", "", "//src:util with //:package_json"},
		{"#dep", "", "package @scope/dep with //:package_json"},
		{"#lib/logo.svg", "", "asset"},
		{"#lib/gone", "", "none"},
		{"#out", "", "none"},
		{"#other", "", "none"},
	} {
		found := JSFind("js")(cfg, index, ImportRef{Root: tc.name, ModuleExt: tc.ext})
		got := "none"
		switch {
		case found.Asset:
			got = "asset"
		case found.Package != "":
			got = "package " + found.Package
		case len(found.Matches) == 1:
			got = found.Matches[0].Label.String()
		}
		for _, with := range found.With {
			got += " with " + with.String()
		}
		if got != tc.want {
			t.Errorf("%q = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestConfigureTSPathsOnce(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"tsconfig.json":       `{"compilerOptions": {"paths": {"@/*": ["./*"]}}}`,
		"bad/tsconfig.json":   `{`,
		"clear/tsconfig.json": `{}`,
	})
	parent := config.New()
	parent.RepoRoot = root
	if err := ConfigureTSPaths(parent, ""); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "tsconfig.json"), []byte("{"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := ConfigureTSPaths(parent, ""); err != nil {
		t.Errorf("second call reloaded: %v", err)
	}
	child := parent.Clone()
	if err := ConfigureTSPaths(child, "app"); err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(tsPathsFor(child).Candidates("@/x"), ","); got != "x" {
		t.Errorf("inherited candidates = %q", got)
	}
	cleared := parent.Clone()
	if err := ConfigureTSPaths(cleared, "clear"); err != nil {
		t.Fatal(err)
	}
	if got := tsPathsFor(cleared).Candidates("@/x"); len(got) != 0 {
		t.Errorf("cleared candidates = %v", got)
	}
	if got := strings.Join(tsPathsFor(parent).Candidates("@/x"), ","); got != "x" {
		t.Errorf("parent leaked child state: %q", got)
	}
	bad := parent.Clone()
	if err := ConfigureTSPaths(bad, "bad"); err == nil || !strings.HasPrefix(err.Error(), "tsconfig: //bad/tsconfig.json: ") {
		t.Errorf("bad error = %v", err)
	}
	if err := ConfigureTSPaths(bad, "bad"); err != nil {
		t.Errorf("bad reported twice: %v", err)
	}
}

func TestUnmarshalJSONC(t *testing.T) {
	in := "{\"a\": \"// not a comment\", /* c */ \"b\": [1, 2,], // tail\n \"c\": \"x,]\",}"
	var got struct {
		A string `json:"a"`
		B []int  `json:"b"`
		C string `json:"c"`
	}
	if err := UnmarshalJSONC([]byte(in), &got); err != nil {
		t.Fatal(err)
	}
	if got.A != "// not a comment" || len(got.B) != 2 || got.C != "x,]" {
		t.Errorf("UnmarshalJSONC = %+v", got)
	}
}

func TestNpmConfigsWithBOM(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"package.json":       "\xEF\xBB\xBF" + `{"type": "module", "devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`,
		"tsconfig.base.json": "{}",
		"app/tsconfig.json":  "\xEF\xBB\xBF" + `{"extends": "../tsconfig.base.json"}`,
	})
	c := cachedConfig(root)
	if esm, err := IsESMPackage(c, "app/src"); !esm || err != nil {
		t.Errorf("IsESMPackage ignored a package.json with a BOM: %v", err)
	}
	if declared, err := RootDeclares(c, "jest-cli", "jest-junit"); !declared || err != nil {
		t.Errorf("RootDeclares ignored a package.json with a BOM: %v", err)
	}
	parents, err := TSConfigDeps(c, "app")
	if err != nil || len(parents) != 1 || parents[0] != "//:tsconfig.base.json" {
		t.Errorf("TSConfigDeps = %q, %v, want [//:tsconfig.base.json]", parents, err)
	}
}

func TestSolutionTSConfigWhoseProjectExtendsIt(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"tsconfig.json":     `{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}, "files": [], "references": [{"path": "./tsconfig.app.json"}]}`,
		"tsconfig.app.json": `{"extends": "./tsconfig.json"}`,
	})
	c := cachedConfig(root)
	source, err := TSConfigSource(c, "")
	if err != nil || source != "tsconfig.app.json" {
		t.Fatalf("TSConfigSource = %q, %v, want tsconfig.app.json", source, err)
	}
	parents, err := TSConfigDeps(c, "")
	if err != nil || len(parents) != 1 || parents[0] != ":tsconfig.json" {
		t.Errorf("TSConfigDeps = %q, %v, want the file the project extends", parents, err)
	}
	if got := candidatesFor(t, root, "", "@/x"); got != "src/x" {
		t.Errorf("paths of the extended solution = %q, want src/x", got)
	}
}

func TestAmbientTSTypesNeedDeclaredPackage(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{"tsconfig.json": `{"extends": "astro/tsconfigs/strict"}`, "package.json": "{}"})
	c := cachedConfig(root)
	if err := ConfigureTSPaths(c, ""); err != nil {
		t.Fatal(err)
	}
	if got := AmbientTSTypes(c); got != nil {
		t.Errorf("AmbientTSTypes = %q, want none without astro in package.json", got)
	}
}

func TestGitIgnoredTSConfigParent(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		".gitignore":                        ".svelte-kit\n.nuxt\n",
		"shared/tsconfig.json":              `{}`,
		"absent/tsconfig.json":              `{"extends": ["../shared/tsconfig.json", "./.svelte-kit/tsconfig.json"]}`,
		"present/tsconfig.json":             `{"extends": ["../shared/tsconfig.json", "./.svelte-kit/tsconfig.json"]}`,
		"present/.svelte-kit/tsconfig.json": `{}`,
		"unreadable/tsconfig.json":          `{"extends": "./.svelte-kit/tsconfig.json"}`,
		"nuxt/tsconfig.json":                `{"extends": "./.nuxt/tsconfig.json"}`,
		"nuxtown/tsconfig.json":             `{"extends": "./.nuxt/tsconfig.json", "compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
		"nuxtmade/tsconfig.json":            `{"extends": "./.nuxt/tsconfig.json"}`,
		"nuxtmade/.nuxt/tsconfig.json":      `{}`,
	})
	unreadable := filepath.Join(root, "unreadable", ".svelte-kit")
	if err := os.Mkdir(unreadable, 0o755); err != nil {
		t.Fatal(err)
	}
	linktest.Link(t, "tsconfig.json", filepath.Join(unreadable, "tsconfig.json"))
	for _, tc := range []struct{ rel, parents, wantErr, hint string }{
		{"absent", "//shared:tsconfig", "", "//absent/.svelte-kit/tsconfig.json"},
		{"present", "//shared:tsconfig", "", ""},
		{"unreadable", "", `extends "./.svelte-kit/tsconfig.json": could not read tsconfig.json: `, ""},
		{"nuxt", "", "", "//nuxt/.nuxt/tsconfig.json"},
		{"nuxtown", "", "", ""},
		{"nuxtmade", "", "", ""},
	} {
		t.Run(tc.rel, func(t *testing.T) {
			c := &config.Config{RepoRoot: root, Exts: map[string]any{}}
			parents, parentsErr := TSConfigDeps(c, tc.rel)
			if got := strings.Join(parents, ","); got != tc.parents {
				t.Errorf("parents = %q, want %q", got, tc.parents)
			}
			for _, err := range []error{parentsErr, ConfigureTSPaths(c, tc.rel)} {
				if (err != nil) != (tc.wantErr != "") || err != nil && !strings.Contains(err.Error(), tc.wantErr) {
					t.Errorf("error = %v, want %q", err, tc.wantErr)
				}
			}
			want := `add "~" to package.json dependencies`
			if tc.hint != "" {
				want = "generate " + tc.hint + ", which is missing and can define this import; " + want
			}
			if got := NpmMissingHint(c, tc.rel, "~/api"); got != want {
				t.Errorf("hint = %q, want %q", got, want)
			}
		})
	}
}

func TestExtendsResolvesWorkspacePackagesAndNamesAbsentOnes(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"pnpm-workspace.yaml":                 "packages:\n  - packages/*\n  - apps/*\n",
		"packages/config/package.json":        `{"name": "@repo/config"}`,
		"packages/config/next.json":           `{"compilerOptions": {"paths": {"@/*": ["./src/*"]}}}`,
		"packages/exported/package.json":      `{"name": "exported", "exports": {"./base": "./presets/base.json"}}`,
		"packages/exported/presets/base.json": `{"compilerOptions": {"paths": {"~/*": ["./lib/*"]}}}`,
		"apps/web/tsconfig.json":              `{"extends": "@repo/config/next.json"}`,
		"apps/api/tsconfig.json":              `{"extends": "exported/base"}`,
		"apps/cli/tsconfig.json":              `{"extends": "@tsconfig/absent/tsconfig.json"}`,
	})
	if got := candidatesFor(t, root, "apps/web", "@/x"); got != "packages/config/src/x" {
		t.Errorf("workspace file: %q", got)
	}
	if got := candidatesFor(t, root, "apps/api", "~/x"); got != "packages/exported/presets/lib/x" {
		t.Errorf("workspace export: %q", got)
	}
	noted := captureStderr(t, func() {
		if _, _, err := LoadTSPaths(&config.Config{RepoRoot: root}, "apps/cli"); err != nil {
			t.Error(err)
		}
	})
	for _, want := range []string{"//apps/cli/tsconfig.json", "@tsconfig/absent is not installed", "pnpm install"} {
		if !strings.Contains(noted, want) {
			t.Errorf("note %q lacks %q", noted, want)
		}
	}
}

func TestHintForAnAliasThatNamesNoFile(t *testing.T) {
	root := t.TempDir()
	writeFiles(t, root, map[string]string{
		"tsconfig.json":    `{"compilerOptions": {"paths": {"$lib/*": ["./src/lib/*"], "*": ["./types/*"]}}}`,
		"src/lib/there.ts": "",
		"package.json":     "{}",
	})
	c := cachedConfig(root)
	if err := ConfigureTSPaths(c, ""); err != nil {
		t.Fatal(err)
	}
	for name, want := range map[string]string{
		"$lib/gone":     `tsconfig.json "paths" maps this import to src/lib/gone, but no file is there`,
		"$lib/there":    `add "$lib" to package.json dependencies`,
		"$lib/there.js": `add "$lib" to package.json dependencies`,
		"left-pad":      `add "left-pad" to package.json dependencies`,
	} {
		if got := NpmMissingHint(c, "", name); got != want {
			t.Errorf("hint of %s = %q, want %q", name, got, want)
		}
	}
}
