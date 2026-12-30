package cc

import (
	"context"
	"maps"
	"path"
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
	bzl "github.com/bazelbuild/buildtools/build"
)

func TestGeneratePackageLevelLibrary(t *testing.T) {
	regular := []string{"demo.cc", "helper.cc", "helper.h", "notes.txt"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.cc":   "#include <string>\n#include \"stuff/thing.h\"\n",
		"pkg/demo/helper.cc": "#include \"pkg/demo/helper.h\"\n",
		"pkg/demo/helper.h":  "#pragma once\n#include <string>\n",
		"pkg/demo/notes.txt": "not a source\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	lib := result.Gen[0]
	if lib.Kind() != LibraryKind || lib.Name() != "demo" {
		t.Fatalf("library = %s(%s), want cc_library(demo)", lib.Kind(), lib.Name())
	}
	if got := strings.Join(lib.AttrStrings("srcs"), ","); got != "demo.cc,helper.cc" {
		t.Errorf("library srcs = %q, want demo.cc,helper.cc", got)
	}
	if got := strings.Join(lib.AttrStrings("hdrs"), ","); got != "helper.h" {
		t.Errorf("library hdrs = %q, want helper.h", got)
	}
	got := common.MustAs[common.ImportSet](result.Imports[0])
	if strings.Join(required(got), ",") != "pkg/demo/helper.h,stuff/thing.h" {
		t.Errorf("library imports = %+v, want [pkg/demo/helper.h stuff/thing.h]", got.Names)
	}
}

func required(set common.ImportSet) []string {
	return slices.DeleteFunc(slices.Clone(set.Names), func(name string) bool { return strings.HasPrefix(name, systemInclude) || set.Conditional[name] })
}

func TestGenerateTestSourcesGetTestRule(t *testing.T) {
	regular := []string{"demo.cc", "demo_test.cc"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.cc":      "#include <string>\n",
		"pkg/demo/demo_test.cc": "#include \"stuff/only_by_test.h\"\nint main() { return 0; }\n",
	}, regular)
	if len(result.Gen) != 2 || len(result.Imports) != 2 {
		t.Fatalf("generated %d rules and %d import sets, want 2 each", len(result.Gen), len(result.Imports))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "demo.cc" {
		t.Errorf("library srcs = %q, want demo.cc", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]); len(required(got)) != 0 {
		t.Errorf("library imports = %+v, want empty", got.Names)
	}
	test := result.Gen[1]
	if test.Kind() != TestKind || test.Name() != "demo_test" || strings.Join(test.AttrStrings("srcs"), ",") != "demo_test.cc" {
		t.Errorf("test = %s(%s) srcs=%v, want cc_test(demo_test) srcs=[demo_test.cc]", test.Kind(), test.Name(), test.AttrStrings("srcs"))
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]); strings.Join(got.Names, ",") != "stuff/only_by_test.h" {
		t.Errorf("test imports = %+v, want [stuff/only_by_test.h]", got.Names)
	}
}

func TestHyphenatedGoogleTestSourceGetsTestRule(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/args-test.cc": "#include \"gtest/gtest.h\"\nTEST(args, one) {}\n",
	}, []string{"args-test.cc"})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != TestKind {
		t.Fatalf("generated %v, want one cc_test", result.Gen)
	}
}

func TestSourceOfAnotherLanguageGetsNoLibrary(t *testing.T) {
	const zig = "load(\"@rules_dx//zig:defs.bzl\", \"zig_binary\")\n\nzig_binary(\n    name = \"tool\",\n    copts = [\"-DFACTOR=2\"],\n    csrcs = [\"twice.c\"],\n    main = \"tool.zig\",\n)\n"
	fixture.Rerun(t, NewLanguage, zig,
		fixture.Step{Write: map[string]string{"tool.zig": "", "twice.c": "int twice(int v) { return FACTOR * v; }\n"}, Want: map[string]string{"demo": ""}},
		fixture.Step{Write: map[string]string{"other.c": "int other(void) { return 0; }\n"}, Want: map[string]string{"demo": LibraryKind, "demo.srcs": `["other.c"]`}},
	)
}

func TestModuleSourcesGetNoTarget(t *testing.T) {
	cases := []struct{ name, source, want string }{
		{"interface unit", "module;\n#include <string>\nexport module demo;\n", "plain.cc"},
		{"implementation unit", "module demo;\n", "plain.cc"},
		{"partition", "export module demo:part;\n", "plain.cc"},
		{"importer", "#include <string>\nimport demo;\nint main() { return 0; }\n", "plain.cc"},
		{"header unit", "import <vector>;\n", "plain.cc"},
		{"conditional import", "#ifdef USE_MODULES\nimport std;\n#endif\n", "plain.cc,unit.cc"},
		{"in a comment", "/*\nimport demo;\n*/\n", "plain.cc,unit.cc"},
		{"variable named module", "void f() {\n  module instance;\n}\n", "plain.cc,unit.cc"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			result := fixture.Generate(t, NewLanguage(), map[string]string{
				"pkg/demo/plain.cc": "int plain() { return 1; }\n",
				"pkg/demo/unit.cc":  tc.source,
			}, []string{"plain.cc", "unit.cc"})
			var got []string
			for _, r := range result.Gen {
				got = append(got, r.AttrStrings("srcs")...)
			}
			if strings.Join(got, ",") != tc.want {
				t.Errorf("srcs = %q, want %s", got, tc.want)
			}
		})
	}
}

func TestGenerateHeaderOnly(t *testing.T) {
	regular := []string{"helper.h"}
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/helper.h": "#pragma once\n#include <string>\n",
	}, regular)
	if len(result.Gen) != 1 || len(result.Imports) != 1 {
		t.Fatalf("generated %d rules and %d import sets, want 1 each", len(result.Gen), len(result.Imports))
	}
	if attr := result.Gen[0].Attr("srcs"); attr != nil {
		t.Errorf("header-only srcs = %v, want absent", result.Gen[0].AttrStrings("srcs"))
	}
	if got := strings.Join(result.Gen[0].AttrStrings("hdrs"), ","); got != "helper.h" {
		t.Errorf("header-only hdrs = %q, want helper.h", got)
	}
}

func TestGenerateMainFollowsSources(t *testing.T) {
	const main = "int main() { return 0; }\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"demo.cc": main}, Want: map[string]string{"demo_bin": BinaryKind, "demo_bin.srcs": `["demo.cc"]`, "demo_bin.deps": "", "demo": ""}},
		fixture.Step{Write: map[string]string{"lib.cc": "int Lib() { return 0; }\n"}, Want: map[string]string{"demo": LibraryKind, "demo.srcs": `["lib.cc"]`, "demo_bin.deps": `[":demo"]`}},
		fixture.Step{Write: map[string]string{"tool.cc": main}, Want: map[string]string{"tool": BinaryKind, "tool.deps": `[":demo"]`, "demo_bin": BinaryKind}},
		fixture.Step{Replace: `srcs = ["tool.cc"],`, New: `srcs = ["tool.cc"], copts = ["-DTOOL"],`, Want: map[string]string{"tool.copts": `["-DTOOL"]`, "tool.deps": `[":demo"]`}},
		fixture.Step{Remove: []string{"lib.cc"}, Want: map[string]string{"demo": "", "demo_bin.deps": "", "tool.deps": ""}},
		fixture.Step{Remove: []string{"demo.cc", "tool.cc"}, Want: map[string]string{"demo_bin": "", "tool": BinaryKind}, Broken: []string{"cc_binary \"tool\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.cc does not exist; fix or delete the target"}},
	)
}

func TestGenerateBenchmarkSourceGetsBenchRule(t *testing.T) {
	const header = "#include <benchmark/benchmark.h>\n"
	for _, tc := range []struct{ kind, content string }{
		{BenchKind, header + "BENCHMARK_MAIN();\n"},
		{BenchKind, header + "int main(int argc, char **argv) { return 0; }\n"},
		{LibraryKind, header + "void Register() {}\n"},
		{LibraryKind, header + "#ifdef ALONE\nBENCHMARK_MAIN();\n#endif\n"},
	} {
		result := fixture.Generate(t, NewLanguage(), map[string]string{"pkg/demo/speed.cc": tc.content}, []string{"speed.cc"})
		if len(result.Gen) != 1 || result.Gen[0].Kind() != tc.kind {
			t.Errorf("%q generated %v, want one %s", tc.content, result.Gen, tc.kind)
		}
	}
}

func TestGenerateBinaryKeepsSourceWithUnseenMain(t *testing.T) {
	for _, tc := range []struct{ kind, content string }{
		{QtBinaryKind, "#include <QtTest/QtTest>\nQTEST_MAIN(Check)\n"},
		{BinaryKind, "int WINAPI WinMain(HINSTANCE, HINSTANCE, LPSTR, int) { return 0; }\n"},
		{BinaryKind, "#ifdef TOOL\nint main() { return 0; }\n#endif\n"},
	} {
		build := tc.kind + "(\n    name = \"tool\",\n    srcs = [\"tool.cc\"],\n)\n"
		fixture.Rerun(t, NewLanguage, build,
			fixture.Step{Write: map[string]string{"tool.cc": tc.content}, Want: map[string]string{"tool": tc.kind, "tool.srcs": `["tool.cc"]`, "demo": ""}},
			fixture.Step{Remove: []string{"tool.cc"}, Want: map[string]string{"tool": ""}},
		)
	}
}

func TestGenerateAndroidBinaryFollowsSources(t *testing.T) {
	const main = "int main() { return 0; }\n"
	for _, tc := range []struct{ name, include, linkopts string }{
		{"android only", "#include <android/log.h>\n", `["-llog"]`},
		{"guarded by a project macro", "#ifndef DEMO_H\n#define DEMO_H\n#if GTEST_OS_LINUX_ANDROID\n#include <android/log.h>\n#endif\n#endif\n", `select({"@platforms//os:android":["-llog",],"//conditions:default":[]})`},
		{"include guard is not a condition", "#ifndef DEMO_H\n#define DEMO_H\n#include <android/log.h>\n#endif\n", `["-llog"]`},
		{"guarded", "#ifdef __ANDROID__\n#include <android/log.h>\n#endif\n", `select({"@platforms//os:android":["-llog",],"//conditions:default":[]})`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			first := fixture.Step{Write: map[string]string{"tool.cc": tc.include + main}, Want: map[string]string{"tool": BinaryKind, "tool.linkopts": tc.linkopts, "tool.deps": ""}}
			library := fixture.Step{Write: map[string]string{"lib.cc": "int Lib() { return 0; }\n"}, Want: map[string]string{"tool.deps": `[":demo"]`, "tool.linkopts": tc.linkopts}}
			gone := []string{"tool.cc"}
			fixture.Rerun(t, NewLanguage, "", first, library, fixture.Step{Remove: gone, Want: map[string]string{"tool": "", "demo": LibraryKind}})
			fixture.Rerun(t, NewLanguage, "", first,
				fixture.Step{Replace: `"-llog"`, New: `"-llog", "-lm"`},
				fixture.Step{Write: library.Write, Want: map[string]string{"tool.deps": ""}},
				fixture.Step{Remove: gone, Want: map[string]string{"tool": BinaryKind}, Broken: []string{"cc_binary \"tool\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.cc does not exist; fix or delete the target"}},
			)
		})
	}
}

func TestImportsIndexListedHeaders(t *testing.T) {
	lang := NewLanguage()
	lib := rule.NewRule(LibraryKind, "demo")
	lib.SetAttr("srcs", []string{"demo.cc", "helper.cc", "demo_test.cc", "notes.txt"})
	lib.SetAttr("hdrs", []string{"demo.h", "helper.h", "demo_test.h"})
	imports := lang.Imports(&config.Config{}, lib, nil)
	if len(imports) != 3 || imports[0].Lang != languageName || imports[0].Imp != "demo.h" || imports[1].Imp != "helper.h" || imports[2].Imp != "demo_test.h" {
		t.Errorf("imports = %+v, want demo.h+helper.h+demo_test.h", imports)
	}
	if got := importNames(lang.Imports(&config.Config{}, lib, rule.EmptyFile("pkg/BUILD.bazel", "pkg"))); got != "pkg/demo.h,demo.h,pkg/helper.h,helper.h,pkg/demo_test.h,demo_test.h" {
		t.Errorf("package imports = %s, want path and basename ids", got)
	}
	if got := importNames(lang.Imports(&config.Config{}, lib, rule.EmptyFile("BUILD.bazel", ""))); got != "demo.h,helper.h,demo_test.h" {
		t.Errorf("root imports = %s, want one id per header", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := lang.Imports(&config.Config{}, rule.NewRule(LibraryKind, "empty"), nil); got != nil {
		t.Errorf("headerless imports = %+v, want nil", got)
	}
}

func importNames(specs []resolve.ImportSpec) string {
	names := make([]string, 0, len(specs))
	for _, s := range specs {
		names = append(names, s.Imp)
	}
	return strings.Join(names, ",")
}

func TestResolveSameNamedHeadersByPath(t *testing.T) {
	l := common.MustAs[*ccLang](NewLanguage())
	l.Before(context.Background())
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	for _, lib := range []struct{ pkg, hdr string }{{"a", "config.h"}, {"b", "config.h"}, {"a/sub", "x.h"}} {
		r := rule.NewRule(LibraryKind, path.Base(lib.pkg))
		r.SetAttr("hdrs", []string{lib.hdr})
		index.AddRule(config.New(), r, rule.EmptyFile(path.Join(lib.pkg, "BUILD.bazel"), lib.pkg))
	}
	index.Finish()
	cfg := fixture.ResolverConfig(t, nil)
	resolveDeps := func(pkg string, includes ...string) string {
		r := rule.NewRule(LibraryKind, path.Base(pkg))
		l.Resolve(cfg, index, nil, r, common.WrapImportSet(includes), label.New("", pkg, path.Base(pkg)))
		return strings.Join(r.AttrStrings("deps"), ",")
	}
	if got := resolveDeps("app", "a/config.h", "b/config.h"); got != "//a,//b" {
		t.Errorf("app deps = %q, want //a,//b", got)
	}
	if got := resolveDeps("a", "config.h", "b/config.h"); got != "//b" {
		t.Errorf("a deps = %q, want //b", got)
	}
	if got := resolveDeps("a", "sub/x.h"); got != "//a/sub" {
		t.Errorf("a sub deps = %q, want //a/sub", got)
	}
	if l.Failed() {
		t.Fatal("path includes recorded a failure")
	}
	resolveDeps("app", "config.h")
	if !l.Failed() {
		t.Error("bare config.h with two candidates resolved, want ambiguous")
	}
}

func TestSchemaHeaderWithoutRulesCcNamesIt(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, root, map[string]string{
		"MODULE.bazel":    "bazel_dep(name = \"rules_dx\")\n",
		"api/point.capnp": "",
		"app/shape.fbs":   "",
		"api/point.proto": "",
		"app/greet.proto": "",
	})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = root
	for _, include := range []struct{ pkg, name, schema string }{
		{"app", "api/point.capnp.h", "api/point.capnp"},
		{"app", "shape_generated.h", "app/shape.fbs"},
		{"app", "api/point.pb.h", "api/point.proto"},
		{"app", "greet.grpc.pb.h", "app/greet.proto"},
	} {
		want := "the C++ binding of " + include.schema + " is written only then"
		if got := missingSchemaBinding(cfg, include.pkg, include.name); !strings.Contains(got, want) {
			t.Errorf("%s: hint = %q, want %q", include.name, got, want)
		}
	}
	if got := missingSchemaBinding(cfg, "app", "other_types.h"); got != "" {
		t.Errorf("header without a schema: hint = %q", got)
	}
}

func TestGenerateRootPackage(t *testing.T) {
	fixture.CheckRootLibrary(t, NewLanguage(), LibraryKind, map[string]string{"lib.cc": "#include <string>\n"}, "lib.cc")
}

func createdBeside(t *testing.T, build string, files map[string]string) (created, removed []*rule.Rule) {
	t.Helper()
	lang, res := cudaFixture(t, build, nil, files)
	file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return fixture.Created(t, lang, file, res), res.Empty
}

func cudaFixture(t *testing.T, build string, archs []string, files map[string]string) (language.Language, language.GenerateResult) {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "demo")
	regular := treetest.Write(t, dir, files)
	cfg := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	if archs != nil {
		cfg.Exts[common.CudaArchsDirective] = archs
	}
	var f *rule.File
	if build != "" {
		var err error
		f, err = rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo", []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		resolver := &resolve.Configurer{}
		resolver.RegisterFlags(nil, "update", cfg)
		if checkErr := resolver.CheckFlags(nil, cfg); checkErr != nil {
			t.Fatal(checkErr)
		}
		resolver.Configure(cfg, "pkg/demo", f)
	}
	lang := NewLanguage()
	res := lang.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "pkg/demo", File: f, RegularFiles: regular})
	return lang, res
}

func TestCudaGenerateOwnedByDirectory(t *testing.T) {
	_, res := cudaFixture(t, "", []string{"compute_89:compute_89,sm_89", "sm_120"}, map[string]string{
		"k.cu": "#include \"pkg/demo/k.cuh\"\n", "k.cuh": "#pragma once\n", "k_test.cu": "int main() {}\n",
	})
	if len(res.Gen) != 1 || res.Gen[0].Kind() != CudaKind || res.Gen[0].Name() != "demo_cuda" {
		t.Fatalf("gen = %+v", res.Gen)
	}
	r := res.Gen[0]
	if got := strings.Join(r.AttrStrings("srcs"), ","); got != "k.cu" {
		t.Errorf("srcs = %q", got)
	}
	if got := strings.Join(r.AttrStrings("hdrs"), ","); got != "k.cuh" {
		t.Errorf("hdrs = %q", got)
	}
	if got := strings.Join(r.AttrStrings("gpu_archs"), "|"); got != "compute_89:compute_89,sm_89|sm_120" {
		t.Errorf("gpu_archs = %q", got)
	}
	if len(res.Imports) != 1 {
		t.Errorf("imports = %v", res.Imports)
	}
}

func TestCudaMissingDirectiveUsesDefault(t *testing.T) {
	_, res := cudaFixture(t, "", nil, map[string]string{"k.cu": "\n"})
	if len(res.Gen) != 1 {
		t.Fatalf("gen = %+v", res.Gen)
	}
	if got := strings.Join(res.Gen[0].AttrStrings("gpu_archs"), "|"); got != "sm_89" {
		t.Errorf("gpu_archs = %q", got)
	}
}

func TestCudaGenerateMain(t *testing.T) {
	const main = "int main() { return 0; }\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"app.cu": main, "k.cu": "\n"}, Want: map[string]string{"demo_cuda.srcs": `["k.cu"]`, "app": CudaBinaryKind, "app.srcs": `["app.cu"]`, "app.gpu_archs": `["sm_89"]`, "app.deps": `[":demo_cuda"]`}},
		fixture.Step{Replace: "srcs = [\"app.cu\"],\n    gpu_archs = [\"sm_89\"]", New: "srcs = [\"app.cu\"],\n    gpu_archs = [\"sm_120\"]", Write: map[string]string{"demo.cu": main}, Want: map[string]string{"demo_bin.srcs": `["demo.cu"]`, "app.gpu_archs": `["sm_120"]`, "demo": ""}},
		fixture.Step{Remove: []string{"app.cu", "demo.cu"}, Want: map[string]string{"demo_cuda": CudaKind, "app": CudaBinaryKind, "demo_bin": ""}, Broken: []string{"cuda_binary \"app\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/app.cu does not exist; fix or delete the target"}},
	)
}

func TestCudaGenerateNvbenchProgram(t *testing.T) {
	for name, include := range map[string]string{"angled": "<nvbench/nvbench.cuh>", "quoted": `"nvbench/nvbench.cuh"`, "part": "<nvbench/main.cuh>"} {
		t.Run(name, func(t *testing.T) {
			_, res := cudaFixture(t, "", []string{"sm_89"}, map[string]string{"app.cu": "#include " + include + "\n\nNVBENCH_MAIN;\n", "k.cu": "\n"})
			if len(res.Gen) != 2 || res.Gen[1].Kind() != CudaBenchKind || res.Gen[1].Name() != "app" {
				t.Fatalf("generated %d: %s %s", len(res.Gen), res.Gen[0].Kind(), res.Gen[0].Name())
			}
		})
	}
}

func TestCudaBinaryNameClashRefuses(t *testing.T) {
	lang, _ := cudaFixture(t, "cuda_binary(name = \"demo\", srcs = [\"main.cu\"], gpu_archs = [\"sm_89\"])\n", []string{"sm_89"}, map[string]string{"main.cu": "int main() {}\n", "k.cu": "\n"})
	fixture.WantRefusal(t, fixture.Refusal(t, lang), "already creates demo_cuda")
}

func TestCudaOwnedFilesProduceNothing(t *testing.T) {
	created, removed := createdBeside(t, "cuda_library(name = \"kernel\", srcs = [\"k.cu\"], hdrs = [\"k.cuh\"], gpu_archs = [\"sm_89\"])\n", map[string]string{"k.cu": "\n", "k.cuh": "\n"})
	if len(created) != 0 || len(removed) != 0 {
		t.Fatalf("created %+v, removed %+v", created, removed)
	}
}

func TestCudaStaleOwnedTargetIsEmptied(t *testing.T) {
	created, removed := createdBeside(t, "cuda_library(name = \"demo_cuda\", srcs = [\"gone.cu\"], gpu_archs = [\"sm_89\"])\ncuda_library(name = \"hand\", srcs = [\"h.cu\"])\n", map[string]string{"h.cu": "\n"})
	if len(created) != 0 || len(removed) != 1 || removed[0].Name() != "demo_cuda" {
		t.Fatalf("created %+v, removed %+v", created, removed)
	}
}

func TestResolveMappedAngleIncludesInCcAndCuda(t *testing.T) {
	_, res := cudaFixture(t, "# gazelle:resolve cc vendor/v.h //third_party:vendor\n", nil, map[string]string{
		"a.cc": "#include <vendor/v.h>\n#include <vector>\n",
		"k.cu": "#include <vendor/v.h>\n#include <cuda_runtime.h>\n#include \"pkg/demo/k.cuh\"\n",
	})
	if len(res.Gen) != 2 || len(res.Imports) != 2 || res.Gen[0].Name() != "demo" || res.Gen[1].Name() != "demo_cuda" {
		t.Fatalf("result = %+v", res)
	}
	if got := strings.Join(required(common.MustAs[common.ImportSet](res.Imports[0])), ","); got != "vendor/v.h" {
		t.Errorf("cc imports = %q, want vendor/v.h", got)
	}
	if got := strings.Join(required(common.MustAs[common.ImportSet](res.Imports[1])), ","); got != "pkg/demo/k.cuh,vendor/v.h" {
		t.Errorf("cuda imports = %q, want pkg/demo/k.cuh,vendor/v.h", got)
	}
}

func TestImportsIndexCudaLibraryHeaders(t *testing.T) {
	lang := NewLanguage()
	r := rule.NewRule(CudaKind, "demo_cuda")
	r.SetAttr("hdrs", []string{"k.cuh", "shared.h", "impl.cu"})
	got := lang.Imports(&config.Config{}, r, nil)
	if len(got) != 2 || got[0].Imp != "k.cuh" || got[1].Imp != "shared.h" {
		t.Fatalf("imports = %+v, want k.cuh and shared.h", got)
	}
}

func androidLib(t *testing.T, files map[string]string) *rule.Rule {
	t.Helper()
	full := make(map[string]string, len(files))
	for name, content := range files {
		full["pkg/demo/"+name] = content
	}
	result := fixture.Generate(t, NewLanguage(), full, slices.Sorted(maps.Keys(files)))
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules, want 1", len(result.Gen))
	}
	return result.Gen[0]
}

func TestGenerateAndroidUnguarded(t *testing.T) {
	lib := androidLib(t, map[string]string{
		"activity.c": "#include <android/native_activity.h>\n#include <android/log.h>\n",
		"looper.c":   "#include <android/looper.h>\n#include <android/log.h>\n",
	})
	if got := strings.Join(lib.AttrStrings("target_compatible_with"), ","); got != "@platforms//os:android" {
		t.Errorf("target_compatible_with = %q", got)
	}
	if got := strings.Join(lib.AttrStrings("linkopts"), ","); got != "-landroid,-llog" {
		t.Errorf("linkopts = %q, want -landroid,-llog", got)
	}
	if lib.Attr("alwayslink") != nil {
		t.Errorf("alwayslink set without an entry point")
	}
}

func TestGenerateAndroidGuardedSelectsLinkopts(t *testing.T) {
	lib := androidLib(t, map[string]string{
		"activity.c": "#include <stddef.h>\n#ifdef __ANDROID__\n#include <android/log.h>\n#include <android/native_activity.h>\n#else\ntypedef struct ANativeActivity ANativeActivity;\n#endif\n",
	})
	if lib.Attr("target_compatible_with") != nil {
		t.Errorf("target_compatible_with set for guarded includes")
	}
	call, ok := lib.Attr("linkopts").(*bzl.CallExpr)
	if !ok {
		t.Fatalf("linkopts = %v, want a select", lib.Attr("linkopts"))
	}
	if fn, fnOK := call.X.(*bzl.Ident); !fnOK || fn.Name != "select" {
		t.Fatalf("linkopts = %s, want a select", bzl.FormatString(call))
	}
	got := bzl.FormatString(call)
	for _, want := range []string{"@platforms//os:android", "-landroid", "-llog", "//conditions:default"} {
		if !strings.Contains(got, want) {
			t.Errorf("linkopts = %s, missing %s", got, want)
		}
	}
}

func TestGenerateJNIOnlyAlwayslink(t *testing.T) {
	lib := androidLib(t, map[string]string{
		"jni_bridge.cc": "#include <jni.h>\n\nextern \"C\" JNIEXPORT jstring JNICALL\nJava_org_example_adoptandroid_NativeBridge_greeting(JNIEnv* env, jclass) {\n  return env->NewStringUTF(\"hi\");\n}\n",
	})
	if lib.Attr("target_compatible_with") != nil || lib.Attr("linkopts") != nil {
		t.Errorf("jni.h alone must stay host-neutral")
	}
	if v, ok := lib.Attr("alwayslink").(*bzl.Ident); !ok || v.Name != "True" {
		t.Errorf("alwayslink = %v, want True", lib.Attr("alwayslink"))
	}
}

func TestGenerateUnknownAndroidHeaderAddsNoLib(t *testing.T) {
	lib := androidLib(t, map[string]string{"api.c": "#include <android/api-level.h>\n"})
	if got := strings.Join(lib.AttrStrings("target_compatible_with"), ","); got != "@platforms//os:android" {
		t.Errorf("target_compatible_with = %q", got)
	}
	if lib.Attr("linkopts") != nil {
		t.Errorf("linkopts set for a header with no library")
	}
}

func TestGenerateHostSourceUnchanged(t *testing.T) {
	lib := androidLib(t, map[string]string{"host.cc": "#include <string>\n#include <vector>\nint Count() { return 1; }\n"})
	for _, attr := range []string{"target_compatible_with", "linkopts", "alwayslink"} {
		if lib.Attr(attr) != nil {
			t.Errorf("%s set on a host source", attr)
		}
	}
}

func TestGenerateAndroidIncludeInComment(t *testing.T) {
	lib := androidLib(t, map[string]string{"host.cc": "// #include <android/log.h>\n/* #include <android/looper.h> */\nint Count() { return 1; }\n"})
	for _, attr := range []string{"target_compatible_with", "linkopts"} {
		if lib.Attr(attr) != nil {
			t.Errorf("%s set from a commented include", attr)
		}
	}
}

func TestCcKindsLeaveAndroidAttrsUnmergeable(t *testing.T) {
	for kind, info := range ccKinds {
		for _, attr := range []string{"target_compatible_with", "linkopts", "alwayslink"} {
			if info.MergeableAttrs[attr] {
				t.Errorf("%s: %s must stay unmergeable", kind, attr)
			}
		}
	}
}

func TestHandwrittenLibraryKeptWhenNamedDifferently(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/demo.cc", "int x;\n")
	fixture.Write(t, root, "pkg/demo/facts.cc", "int y;\n")
	f, err := rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo",
		[]byte("cc_library(name = \"facts\", srcs = [\"facts.cc\"], copts = [\"-O2\"])\n"+
			"cc_library(name = \"old\", srcs = [\"gone.cc\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		File:         f,
		RegularFiles: []string{"demo.cc", "facts.cc"},
	})
	if len(result.Empty) != 1 || result.Empty[0].Name() != "old" {
		t.Errorf("emptied %d rules, want only the stale old", len(result.Empty))
	}
	var demo *rule.Rule
	for _, r := range result.Gen {
		if r.Name() == "demo" {
			demo = r
		}
	}
	if demo == nil {
		t.Fatal("demo library not generated")
	}
	if got := demo.AttrStrings("srcs"); !slices.Equal(got, []string{"demo.cc"}) {
		t.Errorf("demo srcs = %v, want only demo.cc", got)
	}
}

func TestHandwrittenLibraryOwningEverySourceSurvives(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/demo/facts.cc", "int y;\n")
	f, err := rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo",
		[]byte("cc_library(name = \"facts\", srcs = [\"facts.cc\"])\n"))
	if err != nil {
		t.Fatal(err)
	}
	result := NewLanguage().GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		File:         f,
		RegularFiles: []string{"facts.cc"},
	})
	for _, r := range result.Empty {
		if r.Name() == "facts" {
			t.Errorf("hand-written facts library was emptied")
		}
	}
}

func TestGenerateQtIncludeSwitchesKinds(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.cc":      "#include <QtCore/QString>\n",
		"pkg/demo/demo_test.cc": "#include <QtCore/QString>\nint main() { return 0; }\n",
	}, []string{"demo.cc", "demo_test.cc"})
	if len(result.Gen) != 2 {
		t.Fatalf("generated %d rules, want 2", len(result.Gen))
	}
	if got := result.Gen[0].Kind(); got != QtLibraryKind {
		t.Errorf("library kind = %s, want %s", got, QtLibraryKind)
	}
	if got := result.Gen[1].Kind(); got != QtTestKind {
		t.Errorf("test kind = %s, want %s", got, QtTestKind)
	}
}

func TestGenerateBareQtHeaderKeepsCcKinds(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.cc":      "#include <QString>\n",
		"pkg/demo/demo_test.cc": "#include <QString>\nint main() { return 0; }\n",
	}, []string{"demo.cc", "demo_test.cc"})
	if len(result.Gen) != 2 || result.Gen[0].Kind() != LibraryKind || result.Gen[1].Kind() != TestKind {
		t.Fatalf("kinds = %v, want cc_library and cc_test", result.Gen)
	}
}

func TestGenerateQtModulesAndMocHdrs(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/demo.cc":      "#include \"w.h\"\n#include <QtWidgets/QWidget>\n",
		"pkg/demo/w.h":          "class W { Q_OBJECT };\n",
		"pkg/demo/p.h":          "// Q_OBJECT\n",
		"pkg/demo/demo_test.cc": "#include <QtCore/QString>\nint main() { return 0; }\n",
	}, []string{"demo.cc", "w.h", "p.h", "demo_test.cc"})
	lib := result.Gen[0]
	if got := lib.AttrStrings("modules"); !slices.Equal(got, []string{"core", "widgets"}) {
		t.Errorf("modules = %v", got)
	}
	if got := lib.AttrStrings("moc_hdrs"); !slices.Equal(got, []string{"w.h"}) {
		t.Errorf("moc_hdrs = %v", got)
	}
	if got := lib.AttrStrings("hdrs"); !slices.Equal(got, []string{"p.h"}) {
		t.Errorf("hdrs = %v", got)
	}
}

func TestQtModules(t *testing.T) {
	got, err := qtModules(lexCache{}, map[string][]byte{"a.cc": []byte("#include <QtTest/QTest>\n#include <QtQuickTest/x>\n#include <QtQuickTest/y>\n")})
	if err != nil || !slices.Equal(got, []string{"core", "quick_test", "test"}) {
		t.Errorf("qtModules = %v, %v", got, err)
	}
	if _, qtErr := qtModules(lexCache{}, map[string][]byte{"a.cc": []byte("#include <QtSql/QSqlDatabase>\n")}); qtErr == nil || !strings.Contains(qtErr.Error(), "QtSql/QSqlDatabase") {
		t.Errorf("unmapped include error = %v", qtErr)
	}
}

func TestSourceOfAnotherRuleNotClaimed(t *testing.T) {
	for _, tc := range []struct{ file, kind, src string }{
		{"@rules_dx//erlang:defs.bzl", "erlang_nif", "probe_nif.c"},
		{"@rules_dx//python:defs.bzl", "python_extension", "fast.cc"},
	} {
		t.Run(tc.kind, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "pkg/demo/"+tc.src, "int x;\n")
			f, err := rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo",
				[]byte("load(\""+tc.file+"\", \""+tc.kind+"\")\n\n"+tc.kind+"(name = \"native\", srcs = [\""+tc.src+"\"])\n"))
			if err != nil {
				t.Fatal(err)
			}
			result := NewLanguage().GenerateRules(language.GenerateArgs{
				Config:       &config.Config{RepoRoot: root},
				Dir:          filepath.Join(root, "pkg", "demo"),
				Rel:          "pkg/demo",
				File:         f,
				RegularFiles: []string{tc.src},
			})
			if len(result.Gen) != 0 {
				t.Errorf("generated %d rules, want none for a source %s lists", len(result.Gen), tc.kind)
			}
		})
	}
}

func TestWrittenDepsNobodyCanReadProvideHeaders(t *testing.T) {
	const load = `load("@rules_dx//cc:defs.bzl", "cc_library", "cc_test")
load("@rules_dx//cmake:defs.bzl", "cmake_library")

`
	const cmake = `filegroup(
    name = "sources",
    srcs = ["project/include/greet.h"],
)

cmake_library(
    name = "greet",
    lib_source = ":sources",
)

cc_library(
    name = "same_header",
    hdrs = ["project/include/greet.h"],
)

`
	const generated = `genrule(
    name = "config_h",
    outs = ["config.h"],
    cmd = "touch $@",
)

cc_library(
    name = "demo",
    srcs = ["demo.cc"],
    hdrs = [":config_h"],
    visibility = ["//visibility:public"],
)

`
	test := func(deps string) string {
		return "cc_test(\n    name = \"demo_test\",\n    srcs = [\"demo_test.cc\"],\n" + deps + ")\n"
	}
	t.Setenv(common.EnvDropDeps, "1")
	for _, tc := range []struct {
		name, build, source, deps, want string
		files                           map[string]string
	}{
		{
			name: "quoted include of another repository", source: "#include \"cJSON.h\"\n",
			deps: "    deps = [\"@json//:cjson\"],\n", want: "    deps = [\"@json//:cjson\"],\n",
		},
		{
			name: "system include of another repository", source: "#include <gtest/gtest.h>\n",
			deps: "    deps = [\"@googletest//:gtest_main\"],\n", want: "    deps = [\"@googletest//:gtest_main\"],\n",
		},
		{
			name: "header of a CMake project", build: cmake, source: "#include \"greet.h\"\n",
			deps: "    deps = [\":greet\"],\n", want: "    deps = [\":greet\"],\n",
			files: map[string]string{"project/include/greet.h": ""},
		},
		{
			name: "header a rule of the package writes", build: generated, source: "#include \"pkg/demo/config.h\"\n",
			want:  "    deps = [\":demo\"],\n",
			files: map[string]string{"demo.cc": "#include \"pkg/demo/config.h\"\n"},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"demo_test.cc": tc.source}
			maps.Copy(files, tc.files)
			fixture.Rerun(t, NewLanguage, load+tc.build+test(tc.deps), fixture.Step{Write: files, Resolved: load + tc.build + test(tc.want)})
		})
	}
}

func TestImportsIndexVirtualIncludePaths(t *testing.T) {
	cases := []struct {
		name string
		pkg  string
		attr map[string]any
		want string
	}{
		{"strip from the root", "include/geometry", map[string]any{"strip_include_prefix": "/include"}, "geometry/shape.h"},
		{"strip from the package", "lib", map[string]any{"strip_include_prefix": "public"}, "geometry/shape.h"},
		{"added prefix", "lib", map[string]any{"include_prefix": "geometry"}, "geometry/public/geometry/shape.h"},
		{"includes dir", "lib", map[string]any{"includes": []string{"public"}}, "geometry/shape.h"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			header := "shape.h"
			if tc.pkg == "lib" {
				header = "public/geometry/shape.h"
			}
			r := rule.NewRule(LibraryKind, "geometry")
			r.SetAttr("hdrs", []string{header})
			for key, value := range tc.attr {
				r.SetAttr(key, value)
			}
			specs := NewLanguage().Imports(&config.Config{}, r, rule.EmptyFile(path.Join(tc.pkg, "BUILD.bazel"), tc.pkg))
			if !slices.Contains(strings.Split(importNames(specs), ","), tc.want) {
				t.Errorf("imports = %s, want %s", importNames(specs), tc.want)
			}
		})
	}
}

func TestGenerateLibraryUnderIncludeStripsThePrefix(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "include", "geometry")
	regular := treetest.Write(t, dir, map[string]string{"shape.h": "#pragma once\n"})
	cfg := &config.Config{RepoRoot: root, Exts: map[string]any{}}
	res := NewLanguage().GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "include/geometry", RegularFiles: regular})
	if len(res.Gen) != 1 || res.Gen[0].AttrString("strip_include_prefix") != "/include" {
		t.Fatalf("generated %d rules, want one library stripping /include", len(res.Gen))
	}
}

func TestGenerateLibraryBesideASelfNamingFolderStripsTheirParent(t *testing.T) {
	for _, tc := range []struct{ name, spi, want string }{
		{"a child includes itself by folder", "#include \"gtest/gtest.h\"\n", "/test/vendored"},
		{"a child includes itself by angle brackets", "#include <gtest/gtest.h>\n", "/test/vendored"},
		{"a child includes its neighbour", "#include \"gtest.h\"\n", ""},
		{"a child includes a header that is not there", "#include \"gtest/gone.h\"\n", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, filepath.Join(root, "test", "vendored", "gtest"), map[string]string{"gtest.h": "#pragma once\n", "gtest-spi.h": tc.spi})
			dir := filepath.Join(root, "test", "vendored", "gmock")
			regular := treetest.Write(t, dir, map[string]string{"gmock.h": "#include \"gtest/gtest.h\"\n"})
			cfg := &config.Config{RepoRoot: root, Exts: map[string]any{}}
			res := NewLanguage().GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "test/vendored/gmock", RegularFiles: regular})
			if len(res.Gen) != 1 || res.Gen[0].AttrString("strip_include_prefix") != tc.want {
				t.Fatalf("generated %d rules stripping %q, want one stripping %q", len(res.Gen), res.Gen[0].AttrString("strip_include_prefix"), tc.want)
			}
		})
	}
}

func TestResolveTestLinksTheImplementingLibrary(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, filepath.Join(root, "src"), map[string]string{"shape.cpp": "#include \"geometry/shape.h\"\n"})
	treetest.Write(t, filepath.Join(root, "include", "geometry"), map[string]string{"shape.h": "#pragma once\n"})
	l := common.MustAs[*ccLang](NewLanguage())
	l.Before(context.Background())
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	header := rule.NewRule(LibraryKind, "geometry")
	header.SetAttr("hdrs", []string{"shape.h"})
	header.SetAttr("strip_include_prefix", "/include")
	index.AddRule(config.New(), header, rule.EmptyFile(filepath.Join(root, "include/geometry/BUILD.bazel"), "include/geometry"))
	source := rule.NewRule(LibraryKind, "src")
	source.SetAttr("srcs", []string{"shape.cpp"})
	index.AddRule(config.New(), source, rule.EmptyFile(filepath.Join(root, "src/BUILD.bazel"), "src"))
	index.Finish()
	r := rule.NewRule(TestKind, "shape_test")
	l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, common.WrapImportSet([]string{"geometry/shape.h"}), label.New("", "tests", "shape_test"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//include/geometry,//src" {
		t.Errorf("test deps = %q, want the header library and its implementation", got)
	}
}

func TestIncludeOfAnUndeclaredModuleIsNamed(t *testing.T) {
	for _, written := range []string{"<gtest/gtest.h>", `"gtest/gtest.h"`} {
		regular := []string{"demo.cc"}
		args := fixture.Args(t, "pkg/demo", map[string]string{
			"pkg/demo/demo.cc": "#include <string>\n#include " + written + "\n#include <fmt/core.h>\n",
		}, regular)
		args.Config.ModuleToApparentName = func(module string) string {
			if module == "fmt" {
				return module
			}
			return ""
		}
		common.TakeSkippedFiles()
		l := common.MustAs[*ccLang](NewLanguage())
		l.Before(context.Background())
		result := l.GenerateRules(args)
		index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
		index.Finish()
		for i, r := range result.Gen {
			l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, result.Imports[i], label.New("", "pkg/demo", r.Name()))
		}
		notices := common.TakeSkippedFiles()
		if len(notices) != 1 || notices[0].Path != "pkg/demo/demo.cc" || !strings.Contains(notices[0].Message, "dx add --apply bazel:googletest <version>") || !strings.Contains(notices[0].Message, "includes "+written+" from") {
			t.Errorf("notices = %+v, want one that names googletest", notices)
		}
	}
}

func TestGenerateFuzzTestPerHarnessWithoutItsDriver(t *testing.T) {
	const harness = "extern \"C\" int LLVMFuzzerTestOneInput(const unsigned char *data, unsigned long size) { return 0; }\n"
	res := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/one-arg.cc":  harness,
		"pkg/demo/two_args.cc": harness,
		"pkg/demo/main.cc":     "extern \"C\" int LLVMFuzzerTestOneInput(const unsigned char *data, unsigned long size);\nint main() { return LLVMFuzzerTestOneInput(0, 0); }\n",
	}, []string{"main.cc", "one-arg.cc", "two_args.cc"})
	var got []string
	for _, r := range res.Gen {
		got = append(got, r.Kind()+" "+strings.Join(r.AttrStrings("srcs"), ","))
	}
	if want := []string{FuzzKind + " one-arg.cc", FuzzKind + " two_args.cc"}; !slices.Equal(got, want) {
		t.Errorf("generated %q, want %q", got, want)
	}
}

func TestResolveLinksTheLibraryCompilingAnInlineHeader(t *testing.T) {
	for _, suffix := range []string{"-inl", "_inl"} {
		root := t.TempDir()
		treetest.Write(t, filepath.Join(root, "src"), map[string]string{"format.cc": "#include \"fmt/format" + suffix + ".h\"\n"})
		l := common.MustAs[*ccLang](NewLanguage())
		l.Before(context.Background())
		index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
		header := rule.NewRule(LibraryKind, "fmt")
		header.SetAttr("hdrs", []string{"format.h", "format" + suffix + ".h"})
		header.SetAttr("strip_include_prefix", "/include")
		index.AddRule(config.New(), header, rule.EmptyFile(filepath.Join(root, "include/fmt/BUILD.bazel"), "include/fmt"))
		source := rule.NewRule(LibraryKind, "src")
		source.SetAttr("srcs", []string{"format.cc"})
		index.AddRule(config.New(), source, rule.EmptyFile(filepath.Join(root, "src/BUILD.bazel"), "src"))
		index.Finish()
		r := rule.NewRule(BinaryKind, "perf")
		l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, common.WrapImportSet([]string{"fmt/format.h"}), label.New("", "test", "perf"))
		if got := strings.Join(r.AttrStrings("deps"), ","); got != "//include/fmt,//src" {
			t.Errorf("deps with %s = %q, want the header library and its implementation", suffix, got)
		}
	}
}

func TestResolveFollowsTheHeadersOfLinkedLibraries(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, filepath.Join(root, "src"), map[string]string{"format.cc": "#include \"fmt/format-inl.h\"\n"})
	treetest.Write(t, filepath.Join(root, "include", "fmt"), map[string]string{"format.h": "#pragma once\n", "compile.h": "#include \"format.h\"\n"})
	treetest.Write(t, filepath.Join(root, "test"), map[string]string{"library.cc": "#include <fmt/compile.h>\n"})
	l := common.MustAs[*ccLang](NewLanguage())
	l.Before(context.Background())
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	header := rule.NewRule(LibraryKind, "fmt")
	header.SetAttr("hdrs", []string{"compile.h", "format.h"})
	header.SetAttr("strip_include_prefix", "/include")
	index.AddRule(config.New(), header, rule.EmptyFile(filepath.Join(root, "include/fmt/BUILD.bazel"), "include/fmt"))
	for pkg, src := range map[string]string{"src": "format.cc", "test": "library.cc"} {
		source := rule.NewRule(LibraryKind, pkg)
		source.SetAttr("srcs", []string{src})
		index.AddRule(config.New(), source, rule.EmptyFile(filepath.Join(root, pkg, "BUILD.bazel"), pkg))
	}
	index.Finish()
	r := rule.NewRule(BinaryKind, "main")
	r.SetAttr("deps", []string{":test"})
	l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, common.WrapImportSet(nil), label.New("", "test", "main"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//src,:test" {
		t.Errorf("deps = %q, want the library beside it and what its headers need", got)
	}
}

func TestResolveFollowsTheSourcesOfImplementingLibraries(t *testing.T) {
	root := t.TempDir()
	treetest.Write(t, filepath.Join(root, "src", "report"), map[string]string{"report.cpp": "#include \"report/report.h\"\n#include \"geometry/shape.h\"\n"})
	treetest.Write(t, filepath.Join(root, "src", "geometry"), map[string]string{"area.cpp": "#include \"geometry/shape.h\"\n#include \"report/report.h\"\n"})
	l := common.MustAs[*ccLang](NewLanguage())
	l.Before(context.Background())
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	for _, name := range []string{"report", "geometry"} {
		header := rule.NewRule(LibraryKind, name)
		header.SetAttr("hdrs", []string{map[string]string{"report": "report.h", "geometry": "shape.h"}[name]})
		header.SetAttr("strip_include_prefix", "/include")
		index.AddRule(config.New(), header, rule.EmptyFile(filepath.Join(root, "include", name, "BUILD.bazel"), "include/"+name))
	}
	for name, src := range map[string]string{"report": "report.cpp", "geometry": "area.cpp"} {
		source := rule.NewRule(LibraryKind, name)
		source.SetAttr("srcs", []string{src})
		index.AddRule(config.New(), source, rule.EmptyFile(filepath.Join(root, "src", name, "BUILD.bazel"), "src/"+name))
	}
	for name, include := range map[string]string{"cli": "store/store.h", "store": "stdio.h"} {
		treetest.Write(t, filepath.Join(root, name), map[string]string{name + ".c": "#include \"" + name + "/" + name + ".h\"\n#include \"" + include + "\"\n"})
		library := rule.NewRule(LibraryKind, name)
		library.SetAttr("srcs", []string{name + ".c"})
		library.SetAttr("hdrs", []string{name + ".h"})
		index.AddRule(config.New(), library, rule.EmptyFile(filepath.Join(root, name, "BUILD.bazel"), name))
	}
	index.Finish()
	for include, want := range map[string]string{
		"report/report.h": "//include/report,//src/geometry,//src/report",
		"cli/cli.h":       "//cli",
	} {
		r := rule.NewRule(BinaryKind, "app")
		l.Resolve(fixture.ResolverConfig(t, nil), index, nil, r, common.WrapImportSet([]string{include}), label.New("", "app", "app"))
		if got := strings.Join(r.AttrStrings("deps"), ","); got != want {
			t.Errorf("deps of a binary including %s = %q, want %q", include, got, want)
		}
	}
}

func TestGenerateTagsHeaderOnlyCppLibraries(t *testing.T) {
	cases := []struct {
		name   string
		header string
		want   string
	}{
		{"namespace", "#pragma once\nnamespace geometry {\nint Area(int w, int h);\n}\n", "c++"},
		{"template", "#ifndef A_H\n#define A_H\ntemplate <typename T> T twice(T v);\n#endif\n", "c++"},
		{"class", "class Shape {\n int w;\n};\n", "c++"},
		{"c header with a guarded c++ block", "#ifdef __cplusplus\nnamespace compat {}\n#endif\nint area(int w);\n", ""},
		{"c header naming c++ words", "// template <x>\nint class_of(int namespace_id);\n", ""},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			regular := treetest.Write(t, dir, map[string]string{"shape.h": tc.header})
			cfg := &config.Config{RepoRoot: dir, Exts: map[string]any{}}
			res := NewLanguage().GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "geometry", RegularFiles: regular})
			if len(res.Gen) != 1 || strings.Join(res.Gen[0].AttrStrings("tags"), ",") != tc.want {
				t.Fatalf("generated %d rules, want one library with tags %q", len(res.Gen), tc.want)
			}
		})
	}
}

func TestUnreadableTextualHeaderIsAnError(t *testing.T) {
	args := fixture.Args(t, "pkg", map[string]string{"pkg/lib.cc": "#include \"table.inc\"\n", "pkg/table.inc": ""}, []string{"lib.cc", "table.inc"})
	fixture.MakeUnreadable(t, filepath.Join(args.Dir, "table.inc"))
	common.Errors.Reset()
	NewLanguage().GenerateRules(args)
	fixture.WantErrors(t, common.Messages(common.Errors.Take()), "cc: pkg: read table.inc: ")
}

func TestDirectoryNamedBuildIsNoSubpackage(t *testing.T) {
	args := fixture.Args(t, "pkg", map[string]string{"pkg/lib.cc": "#include \"sub/table.inc\"\n", "pkg/sub/table.inc": "1,\n", "pkg/sub/BUILD/out.txt": ""}, []string{"lib.cc"})
	if name, ok := packageFile(args.Dir, args.Rel, "sub/table.inc"); !ok || name != "sub/table.inc" {
		t.Fatalf("packageFile = %q, %v", name, ok)
	}
}

func TestRemovedSourcesLeaveNoStaleTargets(t *testing.T) {
	const main = "int main() { return 0; }\n"
	for _, tc := range []struct {
		name, rel, build string
		files            map[string]string
		want             map[string]string
	}{
		{
			name:  "qt test source",
			build: "qt_cc_library(\n    name = \"app\",\n    srcs = [\"widget.cc\"],\n)\n\nqt_cc_test(\n    name = \"widget_test\",\n    srcs = [\"widget_test.cc\"],\n    deps = [\":app\"],\n)\n",
			files: map[string]string{"widget.cc": "#include <QtCore/QString>\n\nint widget() { return 0; }\n"},
			want:  map[string]string{"widget_test": ""},
		},
		{
			name:  "library source",
			build: "cc_library(\n    name = \"app\",\n    srcs = [\"lib.cc\"],\n)\n\ncc_test(\n    name = \"plain_test\",\n    srcs = [\"plain_test.cc\"],\n    deps = [\":app\"],\n)\n",
			files: map[string]string{"plain_test.cc": main},
			want:  map[string]string{"app": "", "plain_test.deps": ""},
		},
		{
			name:  "program source beside an included file",
			build: "cc_binary(\n    name = \"tool\",\n    srcs = [\n        \"more.inc\",\n        \"tool.cc\",\n    ],\n)\n",
			files: map[string]string{"more.inc": "1,\n"},
			want:  map[string]string{"tool": ""},
		},
		{
			name:  "program source renamed to another extension",
			build: "cc_binary(\n    name = \"tool\",\n    srcs = [\"tool.cc\"],\n)\n",
			files: map[string]string{"tool.cxx": main},
			want:  map[string]string{"tool": "cc_binary", "tool.srcs": "[\"tool.cxx\"]"},
		},
		{
			name:  "moc header",
			build: "qt_cc_test(\n    name = \"panel_test\",\n    srcs = [\"panel_test.cc\"],\n    moc_hdrs = [\"panel_test.h\"],\n)\n",
			files: map[string]string{"panel_test.cc": "#include <QtTest/QTest>\n\nQTEST_MAIN(PanelTest)\n"},
			want:  map[string]string{"panel_test": "qt_cc_test", "panel_test.moc_hdrs": ""},
		},
		{
			name:  "textual library",
			build: "cc_library(\n    name = \"app\",\n    srcs = [\"answer.cc\"],\n    textual_hdrs = [\"more.inc\"],\n)\n\ncc_binary(\n    name = \"tool\",\n    srcs = [\n        \"more.inc\",\n        \"tool.cc\",\n    ],\n    deps = [\":app\"],\n)\n",
			files: map[string]string{"more.inc": "1,\n", "tool.cc": main},
			want:  map[string]string{"app": "", "tool.deps": ""},
		},
		{
			name:  "node addon types",
			build: "javascript_extension(\n    name = \"addon\",\n    srcs = [\"addon.c\"],\n    types = [\"addon.node.d.ts\"],\n)\n",
			files: map[string]string{"addon.c": "#include <node_api.h>\n\nNAPI_MODULE_INIT() { return exports; }\n"},
			want:  map[string]string{"addon": "javascript_extension", "addon.types": ""},
		},
		{
			name:  "headers under the include root",
			rel:   "lib/include",
			build: "cc_library(\n    name = \"include\",\n    hdrs = [\"area.h\"],\n    strip_include_prefix = \"/lib/include\",\n)\n",
			files: map[string]string{"notes.txt": ""},
			want:  map[string]string{"include": ""},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			rel := tc.rel
			if rel == "" {
				rel = "app"
			}
			merged := fixture.MergeDepsAt(t, NewLanguage, rel, tc.files, tc.build)
			file, err := rule.LoadData("BUILD.bazel", rel, []byte(merged))
			if err != nil {
				t.Fatal(err)
			}
			got := map[string]string{}
			for _, r := range file.Rules {
				got[r.Name()] = r.Kind()
				for _, key := range r.AttrKeys() {
					got[r.Name()+"."+key] = bzl.FormatString(r.Attr(key))
				}
			}
			for key, want := range tc.want {
				if got[key] != want {
					t.Errorf("%s = %s, want %q in\n%s", key, got[key], want, merged)
				}
			}
		})
	}
}

func TestGenerateIncludesUnderAConditionAreOptional(t *testing.T) {
	result := fixture.Generate(t, NewLanguage(), map[string]string{
		"pkg/demo/a.cc": "#if HAVE_EXTRA\n#include \"extra/one.h\"\n#include \"extra/both.h\"\n#endif\n#include \"always.h\"\n",
		"pkg/demo/b.cc": "#include \"extra/both.h\"\n",
	}, []string{"a.cc", "b.cc"})
	got := required(common.MustAs[common.ImportSet](result.Imports[0]))
	if strings.Join(got, ",") != "always.h,extra/both.h" {
		t.Errorf("required includes = %v, want [always.h extra/both.h]", got)
	}
}
