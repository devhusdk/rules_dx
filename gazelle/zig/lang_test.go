package zig

import (
	"context"
	"fmt"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

func generate(t *testing.T, lang language.Language, files map[string]string) language.GenerateResult {
	t.Helper()
	return generateWithBuild(t, lang, files, "")
}

func generateWithBuild(t *testing.T, lang language.Language, files map[string]string, build string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "greet")
	regular := treetest.Write(t, dir, files)
	args := language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          "pkg/greet",
		RegularFiles: regular,
	}
	if build != "" {
		f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg/greet", []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args.File = f
	}
	return lang.GenerateRules(args)
}

func failed(lang language.Language) bool { return common.MustAs[*zigLang](lang).Failed() }

func TestGenerateLibraryWithRootAndSources(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, map[string]string{
		"greet.zig": "const util = @import(\"util.zig\");\nconst fmt = @import(\"fmt_lib\");\n",
		"util.zig":  "const std = @import(\"std\");\n",
		"build.zig": "const b = @import(\"never_parsed\");\n",
		"notes.txt": "not a source\n",
	})
	if failed(lang) || len(result.Gen) != 2 {
		t.Fatalf("generated %d rules (failed=%v), want the library and the build script", len(result.Gen), failed(lang))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "greet" || lib.AttrString("main") != "greet.zig" {
		t.Fatalf("library = %s(%s, main=%s)", lib.Kind(), lib.Name(), lib.AttrString("main"))
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "util.zig" {
		t.Errorf("srcs = %q, want util.zig", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "fmt_lib" {
		t.Errorf("imports = %v, want [fmt_lib]", got)
	}
	if lib.Attr("extra_srcs") != nil {
		t.Errorf("extra_srcs = %v, want none", lib.AttrStrings("extra_srcs"))
	}
}

func TestGenerateChecksBuildScriptWithoutCompilingIt(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, map[string]string{
		"build.zig": "const dep = @import(\"some_dependency\");\n",
	})
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules (failed=%v), want the build script", len(result.Gen), failed(lang))
	}
	script := result.Gen[0]
	if script.Kind() != LibraryKind || script.AttrString("main") != "build.zig" {
		t.Fatalf("build script = %s(%s, main=%s)", script.Kind(), script.Name(), script.AttrString("main"))
	}
	if tags := script.AttrStrings("tags"); !slices.Contains(tags, "no-typecheck") {
		t.Errorf("tags = %v, want no-typecheck", tags)
	}
	if specs := lang.Imports(nil, script, nil); len(specs) != 0 {
		t.Errorf("build script is importable as %v", specs)
	}
}

func TestGenerateDropsBuildScriptRuleWithoutItsFile(t *testing.T) {
	lang := NewLanguage()
	result := generateWithBuild(t, lang, map[string]string{"greet.zig": ""},
		"zig_library(\n    name = \"build_script\",\n    main = \"build.zig\",\n)\n")
	if !slices.ContainsFunc(result.Empty, func(r *rule.Rule) bool { return r.Name() == "build_script" }) {
		t.Errorf("empty rules do not drop build_script")
	}
}

func TestGenerateLeavesAListedBuildScriptAlone(t *testing.T) {
	lang := NewLanguage()
	result := generateWithBuild(t, lang, map[string]string{"build.zig": ""},
		"zig_library(\n    name = \"mine\",\n    main = \"build.zig\",\n)\n")
	if slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == "build_script" }) {
		t.Errorf("generated a second target for build.zig")
	}
}

func TestGenerateTracksZonAndEmbeddedFiles(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, map[string]string{
		"greet.zig":    "const util = @import(\"util.zig\");\nconst data = @import(\"data.zon\");\nconst text = @embedFile(\"greeting.txt\");\n",
		"util.zig":     "const banner = @embedFile(\"greeting.txt\");\n",
		"data.zon":     ".{ .name = \"greet\" }\n",
		"greeting.txt": "Hello\n",
	})
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules (failed=%v), want 1", len(result.Gen), failed(lang))
	}
	lib := result.Gen[0]
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "util.zig" {
		t.Errorf("srcs = %q, want util.zig", got)
	}
	if got := strings.Join(lib.AttrStrings("extra_srcs"), ","); got != "data.zon,greeting.txt" {
		t.Errorf("extra_srcs = %q, want data.zon,greeting.txt", got)
	}
}

func TestGenerateFailsOnUntrackableFileRefs(t *testing.T) {
	cases := map[string]map[string]string{
		"parentImport": {"greet.zig": "const x = @import(\"../other/x.zig\");\n"},
		"subdirEmbed":  {"greet.zig": "const logo = @embedFile(\"assets/logo.png\");\n"},
		"windowsPath":  {"greet.zig": "const logo = @embedFile(\"assets\\\\logo.png\");\n"},
		"missingEmbed": {"greet.zig": "const m = @embedFile(\"missing.txt\");\n"},
		"missingZig":   {"greet.zig": "const m = @import(\"gone.zig\");\n"},
		"dotDotSubdir": {"greet.zig": "const logo = @embedFile(\"./assets/logo.png\");\n"},
		"testImport": {
			"greet.zig":      "const t = @import(\"greet_test.zig\");\n",
			"greet_test.zig": "const std = @import(\"std\");\n",
		},
		"buildImport": {
			"greet.zig": "const b = @import(\"build.zig\");\n",
			"build.zig": "const std = @import(\"std\");\n",
		},
	}
	for name, files := range cases {
		lang := NewLanguage()
		result := generate(t, lang, files)
		if !failed(lang) || len(result.Gen) != 0 {
			t.Errorf("%s: generated %d rules (failed=%v), want 0 with a recorded failure", name, len(result.Gen), failed(lang))
		}
	}
}

func TestGenerateResolvesDotSlashRefs(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, map[string]string{
		"greet.zig": "const util = @import(\"./util.zig\");\nconst data = @embedFile(\"./data.txt\");\n",
		"util.zig":  "const std = @import(\"std\");\n",
		"data.txt":  "hi\n",
	})
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules (failed=%v), want 1", len(result.Gen), failed(lang))
	}
	lib := result.Gen[0]
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "util.zig" {
		t.Errorf("srcs = %q, want util.zig", got)
	}
	if got := strings.Join(lib.AttrStrings("extra_srcs"), ","); got != "data.txt" {
		t.Errorf("extra_srcs = %q, want data.txt", got)
	}
}

func TestGenerateAcceptsGenruleOutputs(t *testing.T) {
	lang := NewLanguage()
	result := generateWithBuild(t, lang, map[string]string{
		"greet.zig": "const s = @import(\"schema.zig\");\nconst c = @embedFile(\"catalog.txt\");\n",
	}, "genrule(\n    name = \"gen\",\n    outs = [\"schema.zig\", \"catalog.txt\"],\n    cmd = \"touch $@\",\n)\n")
	if failed(lang) || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules (failed=%v), want 1", len(result.Gen), failed(lang))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("extra_srcs"), ","); got != "catalog.txt,schema.zig" {
		t.Errorf("extra_srcs = %q, want catalog.txt,schema.zig", got)
	}
}

func TestGenerateKeepsHandWrittenExtraSrcs(t *testing.T) {
	const content = "zig_library(\n    name = \"greet\",\n    main = \"greet.zig\",\n    extra_srcs = %s,\n)\n"
	args := fixture.Args(t, "pkg/greet", map[string]string{
		"pkg/greet/greet.zig":    "const name = \"data.zon\";\nconst d = @embedFile(name);\nconst n = @embedFile(\"notes.txt\");\n",
		"pkg/greet/data.zon":     ".{ .name = \"greet\" }\n",
		"pkg/greet/notes.txt":    "",
		"pkg/greet/assets/a.txt": "",
	}, []string{"data.zon", "greet.zig", "notes.txt"})
	for listed, want := range map[string]string{
		`["data.zon", "gone.txt", ":schema_zig", "//banner", "assets"]`:                        `["data.zon", ":schema_zig", "//banner", "assets", "notes.txt"]`,
		`["data.zon"] + select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`: `["data.zon", "notes.txt"] + select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`,
	} {
		wanted, err := build.ParseBuild("BUILD.bazel", []byte("x = "+want))
		if err != nil {
			t.Fatal(err)
		}
		merged := fixture.Merge(t, NewLanguage, args, fmt.Sprintf(content, listed))
		if got, formatted := build.FormatString(merged.Rules[0].Attr("extra_srcs")), build.FormatString(common.MustAs[*build.AssignExpr](wanted.Stmt[0]).RHS); got != formatted {
			t.Errorf("extra_srcs = %s merged into %s, want %s", listed, got, formatted)
		}
	}
}

func TestTheCModuleKeepsItsWrittenLibrary(t *testing.T) {
	const build = `load("@rules_dx//cc:defs.bzl", "cc_library")
load("@rules_dx//zig:defs.bzl", "zig_library")

cc_library(
    name = "hello_c",
    srcs = ["hello.c"],
)

zig_library(
    name = "demo",
    main = "demo.zig",
    visibility = ["//visibility:public"],
%s)
`
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct{ name, source, deps, want string }{
		{"imported", "const c = @import(\"c\");\n", "    deps = [\":hello_c\"],\n", "    deps = [\":hello_c\"],\n"},
		{"not imported", "const std = @import(\"std\");\n", "    deps = [\":hello_c\"],\n", ""},
		{"nothing written", "const c = @import(\"c\");\n", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fixture.Rerun(t, NewLanguage, fmt.Sprintf(build, tc.deps), fixture.Step{
				Write:    map[string]string{"demo.zig": tc.source, "hello.c": ""},
				Resolved: fmt.Sprintf(build, tc.want),
			})
		})
	}
}

func TestAnAliasSettlesAnAmbiguousImport(t *testing.T) {
	const build = `load("@rules_dx//zig:defs.bzl", "zig_library")

alias(
    name = "chosen",
    actual = ":second",
)

zig_library(
    name = "demo",
    main = "demo.zig",
    visibility = ["//visibility:public"],
    deps = [":chosen"],
)

zig_library(
    name = "first",
    import_name = "text",
    main = "first.zig",
)

zig_library(
    name = "second",
    import_name = "text",
    main = "second.zig",
)
`
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, NewLanguage, build, fixture.Step{
		Write:    map[string]string{"demo.zig": "const text = @import(\"text\");\n", "first.zig": "", "second.zig": ""},
		Resolved: build,
	})
}

func TestAWrittenDepOfAnotherRepositoryProvidesItsName(t *testing.T) {
	const build = `load("@rules_dx//zig:defs.bzl", "zig_library")

zig_library(
    name = "demo",
    main = "demo.zig",
    visibility = ["//visibility:public"],
    deps = ["@clap"],
)
`
	t.Setenv(common.EnvDropDeps, "1")
	fixture.Rerun(t, NewLanguage, build, fixture.Step{
		Write:    map[string]string{"demo.zig": "const clap = @import(\"clap\");\n"},
		Resolved: build,
	})
}

func TestAWrittenTestOwnsItsMain(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "zig_test(\n    name = \"by_hand\",\n    size = \"large\",\n    main = \"demo_test.zig\",\n)\n", fixture.Step{
		Write: map[string]string{"demo_test.zig": "test {}\n"},
		Want:  map[string]string{"by_hand": "zig_test", "by_hand.main": `"demo_test.zig"`, "demo_test": ""},
	})
}

func TestGenerateMain(t *testing.T) {
	const main = "pub fn main() void {}\n"
	const mainWithUtil = "const util = @import(\"util.zig\");\n\n" + main
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"cli.zig": main, "root.zig": ""}, Want: map[string]string{"demo.main": `"root.zig"`, "cli": BinaryKind, "cli.main": `"cli.zig"`, "cli.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"cli.zig": mainWithUtil, "util.zig": ""}, Want: map[string]string{"demo.srcs": `["util.zig"]`, "cli.srcs": `["util.zig"]`, "cli.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"cli.zig": main}, Want: map[string]string{"demo.srcs": `["util.zig"]`, "cli.main": `"cli.zig"`, "cli.srcs": ""}},
		fixture.Step{Remove: []string{"cli.zig"}, Want: map[string]string{"demo": LibraryKind, "cli": ""}},
	)
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"cli.zig": mainWithUtil, "util.zig": ""}, Want: map[string]string{"demo": "", "cli.srcs": `["util.zig"]`}},
		fixture.Step{Write: map[string]string{"other.zig": "const util = @import(\"util.zig\");\n", "demo.zig": ""}, Want: map[string]string{"demo.srcs": `["other.zig","util.zig"]`, "cli.srcs": `["util.zig"]`, "cli.deps": `[":demo"]`}},
	)
	fixture.Rerun(t, NewLanguage, "zig_library(\n    name = \"demo\",\n    main = \"util.zig\",\n)\n",
		fixture.Step{Write: map[string]string{"cli.zig": mainWithUtil, "util.zig": ""}, Want: map[string]string{"demo.main": `"util.zig"`, "cli.srcs": `["util.zig"]`}},
	)
	fixture.Rerun(t, NewLanguage, "zig_binary(\n    name = \"cli\",\n    srcs = [\"extra.zig\"],\n    main = \"cli.zig\",\n    tags = [\"manual\"],\n)\n",
		fixture.Step{Write: map[string]string{"cli.zig": mainWithUtil, "util.zig": "", "extra.zig": ""}, Want: map[string]string{"cli.srcs": `["extra.zig","util.zig"]`, "cli.deps": ""}},
	)
}

func TestGenerateMainKeepsHandwrittenBinary(t *testing.T) {
	const build = "zig_binary(\n    name = \"app\",\n    main = \"start.zig\",\n)\n"
	merged := fixture.Rerun(t, NewLanguage, build,
		fixture.Step{Write: map[string]string{"start.zig": "export fn _start() void {}\n", "root.zig": ""}, Want: map[string]string{"demo.main": `"root.zig"`, "demo.srcs": ""}},
	)
	if got := string(merged.Format()); !strings.Contains(got, build) {
		t.Errorf("the handwritten binary changed in\n%s", got)
	}
}

func TestGenerateWithoutRootFails(t *testing.T) {
	for name, files := range map[string]map[string]string{
		"two files":                          {"a.zig": "const x = 1;\n", "b.zig": "const y = 2;\n"},
		"a program that the library imports": {"a.zig": "const app = @import(\"main.zig\");\n", "b.zig": "", "main.zig": "pub fn main() void {}\n"},
	} {
		t.Run(name, func(t *testing.T) {
			lang := NewLanguage()
			if result := generate(t, lang, files); len(result.Gen) != 0 || !failed(lang) {
				t.Fatalf("generated %d rules without a root, want 0 with a recorded failure", len(result.Gen))
			}
		})
	}
}

func TestTheRootOfALibraryIsInMainZig(t *testing.T) {
	const byHand = "zig_library(\n    name = \"demo\",\n    srcs = [\"a.zig\"],\n    main = \"b.zig\",\n)\n"
	for name, tc := range map[string]struct {
		build string
		steps []fixture.Step
	}{
		"new": {"", []fixture.Step{
			{Write: map[string]string{"main.zig": "pub const twice = @import(\"twice.zig\").twice;\n", "twice.zig": ""}, Want: map[string]string{"demo": LibraryKind, "demo.main": `"main.zig"`, "demo.srcs": `["twice.zig"]`}},
			{Write: map[string]string{"root.zig": ""}, Want: map[string]string{"demo.main": `"root.zig"`, "demo.srcs": `["main.zig","twice.zig"]`}},
		}},
		"a main written by hand": {byHand, []fixture.Step{
			{Write: map[string]string{"a.zig": "", "b.zig": "", "main.zig": ""}, Want: map[string]string{"demo.main": `"b.zig"`, "demo.srcs": `["a.zig","main.zig"]`}},
			{Remove: []string{"b.zig"}, Want: map[string]string{"demo.main": `"main.zig"`, "demo.srcs": `["a.zig"]`}},
		}},
		"a library under another name": {strings.Replace(byHand, "demo", "mylib", 1), []fixture.Step{
			{Write: map[string]string{"a.zig": "", "b.zig": ""}, Want: map[string]string{"mylib.main": `"b.zig"`, "demo": ""}},
		}},
	} {
		t.Run(name, func(t *testing.T) { fixture.Rerun(t, NewLanguage, tc.build, tc.steps...) })
	}
}

func TestImportsUseImportNameOrTargetName(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "greet")
	if got := lang.Imports(nil, lib, nil); len(got) != 1 || got[0].Imp != "greet" || got[0].Lang != languageName {
		t.Errorf("imports = %+v, want greet", got)
	}
	lib.SetAttr("import_name", "hello")
	if got := lang.Imports(nil, lib, nil); len(got) != 1 || got[0].Imp != "hello" {
		t.Errorf("imports = %+v, want hello", got)
	}
	if got := lang.Imports(nil, rule.NewRule("filegroup", "greet"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
}

func resolveWith(t *testing.T, libs map[string]*rule.Rule, imports []string) (*rule.Rule, language.Language) {
	t.Helper()
	lang := NewLanguage()
	common.MustAs[*zigLang](lang).Before(context.Background())
	cfg := fixture.ResolverConfig(t, nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	for pkg, lib := range libs {
		f := rule.EmptyFile(filepath.Join(pkg, "BUILD.bazel"), pkg)
		lib.Insert(f)
		index.AddRule(cfg, lib, f)
	}
	index.Finish()
	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet(imports), label.New("", "app", "app"))
	return r, lang
}

func TestResolveFindsLibraryByImportName(t *testing.T) {
	renamed := rule.NewRule(LibraryKind, "greet_lib")
	renamed.SetAttr("main", "greet.zig")
	renamed.SetAttr("import_name", "greet")
	r, lang := resolveWith(t, map[string]*rule.Rule{"pkg/greet": renamed}, []string{"greet", "std"})
	if failed(lang) {
		t.Fatal("resolution failed")
	}
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//pkg/greet:greet_lib" {
		t.Errorf("deps = %q, want //pkg/greet:greet_lib", got)
	}
}

func TestUnresolvedImportFailsGeneration(t *testing.T) {
	_, lang := resolveWith(t, nil, []string{"missing"})
	common.MustAs[*zigLang](lang).AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, `unresolved import "missing"`) {
		t.Fatalf("errors = %q, want the unresolved import", msg)
	}
}

func TestGenerateRootPackage(t *testing.T) {
	cases := []struct {
		repoName, want, main string
	}{
		{"demo-repo", "demo_repo", "demo_repo.zig"},
		{"", "lib", "root.zig"},
		{"demo-repo", "demo", "demo.zig"},
		{"demo-repo", "demo_repo", "demo_repo.zig"},
	}
	zons := []string{"", "", ".{ .name = .demo, }", ".{ .version = \"1\" }"}
	for i, tc := range cases {
		files := map[string]string{
			tc.main:    "const util = @import(\"util.zig\");\n",
			"util.zig": "const std = @import(\"std\");\n",
		}
		if zons[i] != "" {
			files[ManifestFile] = zons[i]
		}
		result := fixture.GenerateRoot(t, NewLanguage(), tc.repoName, files)
		if len(result.Gen) != 1 {
			t.Fatalf("repo %q: generated %d rules, want 1", tc.repoName, len(result.Gen))
		}
		lib := result.Gen[0]
		if lib.Kind() != LibraryKind || lib.Name() != tc.want || lib.AttrString("main") != tc.main {
			t.Fatalf("repo %q: library = %s(%s, main=%s), want %s(main=%s)", tc.repoName, lib.Kind(), lib.Name(), lib.AttrString("main"), tc.want, tc.main)
		}
		if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "util.zig" {
			t.Errorf("repo %q: srcs = %q, want util.zig", tc.repoName, got)
		}
	}
}

func TestGenerateTestSourcesGetTestRule(t *testing.T) {
	lang := NewLanguage()
	result := generate(t, lang, map[string]string{
		"greet.zig":      "const std = @import(\"std\");\n",
		"greet_test.zig": "const std = @import(\"std\");\nconst greet = @import(\"greet.zig\");\n",
	})
	if failed(lang) || len(result.Gen) != 2 {
		t.Fatalf("generated %d rules (failed=%v), want 2", len(result.Gen), failed(lang))
	}
	if lib := result.Gen[0]; lib.Kind() != LibraryKind || lib.AttrString("main") != "greet.zig" || len(lib.AttrStrings("srcs")) != 0 {
		t.Errorf("library = %s(%s) main=%q srcs=%v, want main greet.zig only", lib.Kind(), lib.Name(), lib.AttrString("main"), lib.AttrStrings("srcs"))
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "greet_test" || test.AttrString("main") != "greet_test.zig" {
		t.Errorf("test = %s(%s) main=%q, want zig_test(greet_test) main=greet_test.zig", test.Kind(), test.Name(), test.AttrString("main"))
	}
}

func TestATestFollowsTheFilesItImports(t *testing.T) {
	const importsUtil = "const util = @import(\"util.zig\");\n"
	files := map[string]string{"demo.zig": "", "util.zig": "", "more.zig": "", "demo_test.zig": importsUtil}
	for name, tc := range map[string]struct {
		build string
		steps []fixture.Step
	}{
		"new": {"", []fixture.Step{
			{Write: files, Want: map[string]string{"demo.srcs": `["more.zig","util.zig"]`, "demo_test.main": `"demo_test.zig"`, "demo_test.srcs": `["util.zig"]`}},
			{Write: map[string]string{"util.zig": "const more = @import(\"more.zig\");\n"}, Want: map[string]string{"demo.srcs": `["more.zig","util.zig"]`, "demo_test.srcs": `["more.zig","util.zig"]`}},
			{Write: map[string]string{"demo_test.zig": "test {}\n"}, Want: map[string]string{"demo.srcs": `["more.zig","util.zig"]`, "demo_test.main": `"demo_test.zig"`, "demo_test.srcs": ""}},
			{Write: map[string]string{"demo_test.zig": importsUtil}, Want: map[string]string{"demo_test.srcs": `["more.zig","util.zig"]`}},
			{Write: map[string]string{"other_test.zig": importsUtil}, Want: map[string]string{"demo_test.main": `"demo_test.zig"`, "other_test.main": `"other_test.zig"`, "other_test.srcs": `["more.zig","util.zig"]`}},
			{Remove: []string{"demo_test.zig"}, Want: map[string]string{"demo_test": "", "demo.srcs": `["more.zig","util.zig"]`}},
		}},
		"srcs added by hand": {"zig_test(\n    name = \"demo_test\",\n    size = \"large\",\n    srcs = [\"util.zig\"],\n    main = \"demo_test.zig\",\n)\n", []fixture.Step{
			{Write: files, Want: map[string]string{"demo.srcs": `["more.zig","util.zig"]`, "demo_test.size": `"large"`, "demo_test.srcs": `["util.zig"]`}},
		}},
		"a generated source": {"zig_test(\n    name = \"demo_test\",\n    srcs = [\":gen_util\"],\n    main = \"demo_test.zig\",\n)\n", []fixture.Step{
			{Write: map[string]string{"demo.zig": "", "demo_test.zig": importsUtil}, Want: map[string]string{"demo_test.srcs": `[":gen_util"]`}},
		}},
		"files of other folders": {"zig_test(\n    name = \"demo_test\",\n    extra_srcs = [\"assets/a.txt\"],\n    main = \"demo_test.zig\",\n)\n", []fixture.Step{
			{Write: map[string]string{"demo.zig": "", "assets/a.txt": "", "b.txt": "", "demo_test.zig": "const a = @embedFile(\"assets/a.txt\");\nconst b = @embedFile(\"b.txt\");\n"}, Want: map[string]string{"demo_test.extra_srcs": `["assets/a.txt","b.txt"]`}},
		}},
		"files it cannot list": {"", []fixture.Step{
			{
				Write: map[string]string{"demo.zig": "", "b.txt": "", "assets/a.txt": "", "demo_test.zig": "const a = @embedFile(\"assets/a.txt\");\nconst b = @embedFile(\"b.txt\");\nconst c = @import(\"gone.zig\");\n"},
				Want:  map[string]string{"demo_test.main": `"demo_test.zig"`, "demo_test.extra_srcs": `["b.txt"]`},
				Skipped: []string{
					`pkg/demo/demo_test.zig does not build in zig_test "demo_test": demo_test.zig reads "assets/a.txt" outside this directory; move it here or write this zig_test by hand and add # gazelle:exclude`,
					`pkg/demo/demo_test.zig does not build in zig_test "demo_test": demo_test.zig reads "gone.zig", which is missing from this directory and is not an output of a rule here`,
				},
			},
		}},
		"a source of another folder": {"zig_test(\n    name = \"demo_test\",\n    srcs = [\"sub/x.zig\"],\n    main = \"demo_test.zig\",\n)\n", []fixture.Step{
			{Write: map[string]string{"demo.zig": "", "sub/x.zig": "", "demo_test.zig": "const x = @import(\"sub/x.zig\");\n"}, Want: map[string]string{"demo_test.srcs": `["sub/x.zig"]`}},
		}},
	} {
		t.Run(name, func(t *testing.T) { fixture.Rerun(t, NewLanguage, tc.build, tc.steps...) })
	}
}

func TestGenerateReportsAnUnreadableManifest(t *testing.T) {
	fixture.CheckReads(t, NewLanguage, ManifestFile, func(t *testing.T) language.GenerateArgs {
		return fixture.Args(t, "", map[string]string{
			ManifestFile: ".{ .name = .demo }\n",
			"root.zig":   "pub fn f() void {}\n",
		}, []string{ManifestFile, "root.zig"})
	})
}

func TestGenerateIgnoresTheManifestOfAPackageWithoutSources(t *testing.T) {
	lang := NewLanguage()
	fixture.GenerateAt(t, lang, "", map[string]string{ManifestFile + "/file": "", "docs.md": ""}, []string{ManifestFile, "docs.md"})
	fixture.WantRefusals(t, lang, nil)
}

func TestGenerateKeepsSourcesOfInFileTests(t *testing.T) {
	const build = "zig_test(\n    name = \"demo_unit\",\n    main = \"demo.zig\",\n)\n"
	merged := fixture.Rerun(t, NewLanguage, "zig_library(\n    name = \"demo\",\n    srcs = [\"util.zig\"],\n    main = \"demo.zig\",\n)\n\n"+build,
		fixture.Step{Write: map[string]string{"demo.zig": "const util = @import(\"util.zig\");\n\ntest \"demo\" {}\n", "util.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": `["util.zig"]`}},
		fixture.Step{Write: map[string]string{"more.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": `["more.zig","util.zig"]`}},
	)
	if got := string(merged.Format()); !strings.Contains(got, build) {
		t.Errorf("the handwritten test changed in\n%s", got)
	}
}

func TestGenerateMainImportedByLibrary(t *testing.T) {
	const main = "pub fn main() void {}\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"root.zig": "const util = @import(\"util.zig\");\n", "util.zig": "const cli = @import(\"cli.zig\");\n", "cli.zig": main}, Want: map[string]string{"demo.main": `"root.zig"`, "demo.srcs": `["cli.zig","util.zig"]`, "cli.main": `"cli.zig"`, "cli.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"util.zig": ""}, Want: map[string]string{"demo.srcs": `["util.zig"]`, "cli.main": `"cli.zig"`}},
	)
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"root.zig": "const cli = @import(\"cli.zig\");\n", "cli.zig": main}, Want: map[string]string{"demo.main": `"root.zig"`, "demo.srcs": `["cli.zig"]`, "cli.deps": `[":demo"]`}},
		fixture.Step{Remove: []string{"root.zig"}, Want: map[string]string{"demo": "", "cli": BinaryKind, "cli.main": `"cli.zig"`, "cli.deps": ""}},
	)
}

func TestGenerateMainReportsUnresolvedImportsOfABinaryWithDeps(t *testing.T) {
	result := generateWithBuild(t, NewLanguage(), map[string]string{
		"main.zig": "const nope = @import(\"nope\");\npub fn main() void {}\n",
	}, "zig_binary(\n    name = \"main\",\n    main = \"main.zig\",\n    deps = [\"//other\"],\n)\n")
	for i, r := range result.Gen {
		if r.Name() == "main" {
			if got := common.MustAs[common.ImportSet](result.Imports[i]); got.Optional || !slices.Contains(got.Names, "nope") {
				t.Errorf("imports = %+v, want a required nope", got)
			}
			return
		}
	}
	t.Fatal("no main rule")
}
