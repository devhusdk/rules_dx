package common

import (
	"context"
	"errors"
	"flag"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	dotLanguage = "dot"
	dotKind     = "dot_library"
)

func isDotStdLib(name string) bool { return strings.HasPrefix(name, "dot.") }

func dotSpec() SingleLangSpec {
	return SingleLangSpec{
		LanguageName:   dotLanguage,
		LibraryKind:    dotKind,
		Kinds:          map[string]rule.KindInfo{dotKind: LibraryKindInfo()},
		DefsPackage:    "dot:defs.bzl",
		ImportAttr:     "srcs",
		Identity:       func(name string) string { return strings.TrimSuffix(path.Base(name), ".dot") },
		IsImportSource: func(name string) bool { return HasExt(name, []string{".dot"}) },
		IsTestSource:   func(name string) bool { return strings.HasSuffix(path.Base(name), "_test.dot") },
		IsStdLib:       isDotStdLib,
		UnresolvedHint: "add a local dot_library or an exact # gazelle:resolve mapping",
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			return GenerateSingleDir(args, kinds, SingleDirSpec{
				LanguageName: dotLanguage,
				LibraryKind:  dotKind,
				IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
				DirName:      DirTargetName,
				DefinesMain:  func([]byte) bool { return false },
				ParseImports: func([]byte) []string { return nil },
				IsStdLib:     isDotStdLib,
				Wrap:         WrapImportSet,
			}, rep)
		},
	}
}

func newDotLang() *SingleLang { return NewSingleLang(dotSpec()) }

func dotFile(t *testing.T, root, name, content string) {
	t.Helper()
	file := filepath.Join(root, filepath.FromSlash(name))
	if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(file, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestConfigureCollectsIgnoreWitness(t *testing.T) {
	cfg := config.New()
	if got := UsedIgnores(cfg, dotLanguage); got != nil {
		t.Fatalf("absent config: %v", got)
	}
	cfg.Exts[dotLanguage] = "wrong type"
	if got := UsedIgnores(cfg, dotLanguage); got != nil {
		t.Fatalf("foreign config: %v", got)
	}
	delete(cfg.Exts, dotLanguage)
	l := newDotLang()
	f := &rule.File{Directives: []rule.Directive{{Key: "other", Value: "ignored"}, {Key: "dx_ignore_import", Value: "dot Widget"}}}
	l.Configure(cfg, "parent", f)
	l.Configure(cfg, "parent/child", nil)
	entry := MatchingIgnore(cfg, dotLanguage, "Widget")
	if entry == nil || entry.Path != "parent" {
		t.Fatalf("inherited ignore: %+v", entry)
	}
	entry.MarkUsed("parent/child")
	conf := MustAs[*IgnoreConfig](cfg.Exts[dotLanguage])
	conf.Ignores = append(conf.Ignores, nil, entry, &IgnoreEntry{Value: "Unused", Path: "parent"})
	got := UsedIgnores(cfg, dotLanguage)
	if len(got) != 1 || got[0].Path != "parent" || got[0].Value != "Widget" || !reflect.DeepEqual(got[0].UsedBy, []string{"parent/child"}) {
		t.Fatalf("used ignores: %v", got)
	}
	l.Configure(cfg, "parent", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot"}}})
	if len(l.errors) != 1 {
		t.Fatalf("malformed ignore accepted: %v", l.errors)
	}
}

func TestConfigureAcceptsBothIgnoreSpellings(t *testing.T) {
	cfg := config.New()
	l := newDotLang()
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{
		{Key: "dx_ignore_import", Value: "dot Short"},
		{Key: "dx_ignore_import", Value: "dot Long"},
		{Key: "dx_ignore_import", Value: "other dot Foreign"},
		{Key: "dx_ignore_import", Value: ""},
		{Key: "dx_ignore_import", Value: "other"},
	}})
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	conf := MustAs[*IgnoreConfig](cfg.Exts[dotLanguage])
	if len(conf.Ignores) != 2 || conf.Ignores[0].Value != "Short" || conf.Ignores[1].Value != "Long" {
		t.Fatalf("ignores = %+v, want Short and Long", conf.Ignores)
	}
	for _, value := range []string{"Short", "Long"} {
		if MatchingIgnore(cfg, dotLanguage, value) == nil {
			t.Errorf("missing ignore for %q", value)
		}
	}
	if MatchingIgnore(cfg, dotLanguage, "Foreign") != nil {
		t.Error("an ignore naming another language was accepted")
	}
}

func TestConfigureRejectsAMislabelledLongSpelling(t *testing.T) {
	cfg := config.New()
	l := newDotLang()
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot other Widget"}}})
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "malformed # gazelle:dx_ignore_import") {
		t.Fatalf("errors = %v, want one malformed ignore", l.errors)
	}
	if got := len(MustAs[*IgnoreConfig](cfg.Exts[dotLanguage]).Ignores); got != 0 {
		t.Fatalf("ignores = %d, want 0", got)
	}
}

func TestConfigurePicksTheNearestIgnore(t *testing.T) {
	cfg := config.New()
	l := newDotLang()
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Widget"}}})
	l.Configure(cfg, "pkg/sub", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Widget"}}})
	entry := MatchingIgnore(cfg, dotLanguage, "Widget")
	if entry == nil || entry.Path != "pkg/sub" {
		t.Fatalf("nearest ignore = %+v, want the pkg/sub one", entry)
	}
}

func TestAfterResolvingDepsReportsToSink(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	l.fail(InPackage("x"), "dot: boom")
	l.AfterResolvingDeps(context.Background())
	got := Errors.Take()
	want := []GenerationError{{Language: dotLanguage, Package: InPackage("x"), Message: "dot: boom"}}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("sink = %#v, want %#v", got, want)
	}
}

func TestAfterResolvingDepsSortsErrors(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	l.fail(InPackage("x"), "dot: second")
	l.fail(InPackage("x"), "dot: first")
	l.AfterResolvingDeps(context.Background())
	got := Errors.Take()
	if len(got) != 2 || got[0].Message != "dot: first" || got[1].Message != "dot: second" {
		t.Fatalf("sink = %#v, want sorted errors", got)
	}
}

func TestAfterResolvingDepsCleanReportsNothing(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	l.AfterResolvingDeps(context.Background())
	if len(l.errors) != 0 {
		t.Errorf("errors = %v", l.errors)
	}
	if got := Errors.Take(); got != nil {
		t.Errorf("sink = %#v, want empty", got)
	}
}

func TestAfterResolvingDepsReportsStaleIgnore(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	cfg := config.New()
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Unused"}}})
	l.generated.Add("pkg")
	l.AfterResolvingDeps(context.Background())
	got := Errors.Take()
	if len(got) != 1 || !strings.Contains(got[0].Message, "stale # gazelle:dx_ignore_import") {
		t.Fatalf("sink = %#v, want stale ignore failure", got)
	}
}

func TestAfterResolvingDepsKeepsIgnoresInAPartialRun(t *testing.T) {
	l := newDotLang()
	cfg := config.New()
	flags := flag.NewFlagSet("update", flag.ContinueOnError)
	flags.Bool("r", true, "")
	if err := flags.Parse([]string{"-r=false"}); err != nil {
		t.Fatal(err)
	}
	if err := l.CheckFlags(flags, cfg); err != nil {
		t.Fatal(err)
	}
	l.Before(context.Background())
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Used.Below"}}})
	l.generated.Add("pkg")
	l.AfterResolvingDeps(context.Background())
	if got := Errors.Take(); len(got) != 0 {
		t.Errorf("sink = %#v, want no stale report: a partial run does not see the packages below", got)
	}
}

func TestAfterResolvingDepsSkipsIgnoresOutsideGeneratedPackages(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	cfg := config.New()
	l.Configure(cfg, "c", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Unused"}}})
	l.GenerateRules(language.GenerateArgs{Config: cfg, Rel: "a"})
	l.AfterResolvingDeps(context.Background())
	if len(l.errors) != 0 {
		t.Errorf("errors = %v, want the out-of-scope directive skipped", l.errors)
	}
}

func TestBeforeClearsErrorsAndIgnores(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	l.fail(InPackage("x"), "dot: boom")
	cfg := config.New()
	l.Configure(cfg, "pkg", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Widget"}}})
	if !l.Failed() {
		t.Fatal("Failed() = false with a recorded error")
	}
	l.Before(context.Background())
	if l.Failed() || len(l.ignores) != 0 {
		t.Fatalf("Before left %v / %v", l.errors, l.ignores)
	}
}

func TestAFailureStopsOnlyThePackageItWasFoundIn(t *testing.T) {
	spec := dotSpec()
	spec.Generate = func(args language.GenerateArgs, _ map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
		if args.Rel == "bad" {
			rep.Fail(InPackage("elsewhere"), "dot: boom")
		}
		if rep.Failed() {
			return language.GenerateResult{}
		}
		return language.GenerateResult{Gen: []*rule.Rule{rule.NewRule(dotKind, "made")}, Imports: []any{nil}}
	}
	l := NewSingleLang(spec)
	l.Before(context.Background())
	for _, tc := range []struct {
		rel  string
		want int
	}{{"bad", 0}, {"good", 1}} {
		cfg := config.New()
		cfg.RepoRoot = t.TempDir()
		if got := l.GenerateRules(language.GenerateArgs{Config: cfg, Rel: tc.rel}); len(got.Gen) != tc.want {
			t.Errorf("%s: generated %d rules, want %d", tc.rel, len(got.Gen), tc.want)
		}
	}
	if len(l.errors) != 1 || l.errors[0].Generating != InPackage("bad") {
		t.Errorf("errors = %+v, want the one found in bad", l.errors)
	}
}

func TestLanguageMetadata(t *testing.T) {
	l := newDotLang()
	if _, ok := l.Kinds()[dotKind]; l.Name() != dotLanguage || !ok || l.CheckFlags(flag.NewFlagSet("test", flag.ContinueOnError), config.New()) != nil {
		t.Fatal("invalid language metadata")
	}
	l.RegisterFlags(flag.NewFlagSet("test", flag.ContinueOnError), "update", config.New())
	l.Configure(config.New(), "pkg", nil)
	l.DoneGeneratingRules()
	if got := l.KnownDirectives(); len(got) != 1 || got[0] != "dx_ignore_import" {
		t.Fatalf("directives = %v, want [dx_ignore_import]", got)
	}
	if l.Embeds(nil, label.NoLabel) != nil {
		t.Fatal("invalid embeds")
	}
	loads := l.ApparentLoads(func(name string) string {
		if name == "rules_dx" {
			return "renamed_dx"
		}
		return ""
	})
	if len(loads) != 1 || loads[0].Name != "@renamed_dx//dot:defs.bzl" || strings.Join(loads[0].Symbols, ",") != dotKind {
		t.Errorf("apparent loads = %+v", loads)
	}
	if defaults := l.Loads(); len(defaults) != 1 || defaults[0].Name != "@rules_dx//dot:defs.bzl" {
		t.Errorf("default loads = %+v", defaults)
	}
	defaultApparent := l.ApparentLoads(func(string) string { return "" })
	if defaultApparent[0].Name != "@rules_dx//dot:defs.bzl" {
		t.Errorf("default apparent loads = %+v", defaultApparent)
	}
}

func TestImportsIndexesTheImportAttr(t *testing.T) {
	l := newDotLang()
	lib := rule.NewRule(dotKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.dot", "Helper.dot", "Demo_test.dot", "notes.txt"})
	imports := l.Imports(&config.Config{}, lib, nil)
	if len(imports) != 2 || imports[0].Lang != dotLanguage || imports[0].Imp != "Demo" || imports[1].Imp != "Helper" {
		t.Errorf("imports = %+v, want Demo+Helper identities", imports)
	}
	if got := l.Imports(&config.Config{}, rule.NewRule("filegroup", "demo"), nil); got != nil {
		t.Errorf("other-kind imports = %+v, want nil", got)
	}
	if got := l.Imports(&config.Config{}, rule.NewRule(dotKind, "empty"), nil); got != nil {
		t.Errorf("srcless imports = %+v, want nil", got)
	}
}

func TestImportsWithoutIdentityIndexesQualifiedIDsOnly(t *testing.T) {
	spec := dotSpec()
	spec.Identity = nil
	var paths []string
	spec.QualifiedIDs = func(path string) ([]string, error) {
		paths = append(paths, path)
		return []string{"Acme.Demo"}, nil
	}
	l := NewSingleLang(spec)
	tmp := t.TempDir()
	lib := rule.NewRule(dotKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.dot", "Helper.dot", "Demo_test.dot"})
	imports := l.Imports(&config.Config{}, lib, &rule.File{Path: filepath.Join(tmp, "BUILD.bazel")})
	if len(imports) != 1 || imports[0].Lang != dotLanguage || imports[0].Imp != "Acme.Demo" {
		t.Errorf("imports = %+v, want only Acme.Demo", imports)
	}
	if want := []string{filepath.Join(tmp, "Demo.dot"), filepath.Join(tmp, "Helper.dot")}; !slices.Equal(paths, want) {
		t.Errorf("qualified paths = %v, want %v", paths, want)
	}
	if got := l.Imports(&config.Config{}, lib, nil); got != nil {
		t.Errorf("nil file imports = %+v, want nil", got)
	}
}

func TestImportsPathIdentityQualifiesWithPackage(t *testing.T) {
	spec := dotSpec()
	spec.PathIdentity = true
	l := NewSingleLang(spec)
	lib := rule.NewRule(dotKind, "util")
	lib.SetAttr("srcs", []string{"util.dot"})
	imports := l.Imports(&config.Config{}, lib, &rule.File{Pkg: "a"})
	if len(imports) != 1 || imports[0].Imp != "a/util" {
		t.Errorf("imports = %+v, want a/util", imports)
	}
}

func TestImportsWithoutATestSourceFilter(t *testing.T) {
	spec := dotSpec()
	spec.IsTestSource = nil
	l := NewSingleLang(spec)
	lib := rule.NewRule(dotKind, "demo")
	lib.SetAttr("srcs", []string{"Demo.dot", "Demo_test.dot", "notes.txt"})
	imports := l.Imports(&config.Config{}, lib, nil)
	if len(imports) != 2 || imports[0].Imp != "Demo" || imports[1].Imp != "Demo_test" {
		t.Errorf("imports = %+v, want Demo and Demo_test", imports)
	}
}

func TestWrapAndUnwrapImportSet(t *testing.T) {
	names, ok := UnwrapImportSet(WrapImportSet([]string{"B", "A"}))
	if !ok || strings.Join(names, ",") != "B,A" {
		t.Errorf("round trip = %v, %v", names, ok)
	}
	if unwrapped, namesOK := UnwrapImportSet(WrapImportSet(nil)); !namesOK || unwrapped != nil {
		t.Errorf("empty set = %v, %v", unwrapped, namesOK)
	}
	if unwrapped, namesOK := UnwrapImportSet("other"); namesOK || unwrapped != nil {
		t.Errorf("foreign raw = %v, %v", unwrapped, namesOK)
	}
}

func TestHasExt(t *testing.T) {
	exts := []string{".a", ".b"}
	if !HasExt("pkg/x.a", exts) || !HasExt("pkg/x.b", exts) {
		t.Error("HasExt missed a listed extension")
	}
	if HasExt("pkg/x.c", exts) || HasExt("pkg/x", exts) || HasExt("x", nil) {
		t.Error("HasExt matched an unlisted name")
	}
}

func TestGenerateRulesDelegatesToTheSpec(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "demo")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	l := newDotLang()
	result := l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          "pkg/demo",
		RegularFiles: []string{"notes.txt"},
	})
	if len(result.Gen) != 0 {
		t.Fatalf("generated %d rules for a non-source directory, want 0", len(result.Gen))
	}
	dotFile(t, root, "pkg/demo/Demo.dot", "nothing to import\n")
	result = l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          dir,
		Rel:          "pkg/demo",
		RegularFiles: []string{"Demo.dot"},
	})
	if len(result.Gen) != 1 || result.Gen[0].Kind() != dotKind || result.Gen[0].Name() != "demo" {
		t.Fatalf("generated %+v, want one dot_library(demo)", result.Gen)
	}
	if names, ok := UnwrapImportSet(result.Imports[0]); !ok || len(names) != 0 {
		t.Errorf("imports = %v, %v, want an empty set", names, ok)
	}
}

func TestGenerateRootPackage(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "Root.dot", "nothing to import\n")
	for _, tc := range []struct{ repoName, want string }{{"demo-repo", "demo_repo"}, {"", "lib"}} {
		result := newDotLang().GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root, RepoName: tc.repoName},
			Dir:          root,
			Rel:          "",
			RegularFiles: []string{"Root.dot"},
		})
		if len(result.Gen) != 1 || result.Gen[0].Kind() != dotKind || result.Gen[0].Name() != tc.want {
			t.Fatalf("repo %q: generated %+v, want one dot_library(%s)", tc.repoName, result.Gen, tc.want)
		}
	}
}

func extendedDotLang(extend func(r *rule.Rule, files []string, contents map[string][]byte) error) *SingleLang {
	spec := dotSpec()
	spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
		return GenerateSingleDir(args, kinds, SingleDirSpec{
			LanguageName: dotLanguage,
			LibraryKind:  dotKind,
			IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
			DirName:      DirTargetName,
			DefinesMain:  func([]byte) bool { return false },
			ParseImports: func([]byte) []string { return nil },
			Extend:       extend,
			Wrap:         WrapImportSet,
		}, rep)
	}
	return NewSingleLang(spec)
}

func generateExtended(t *testing.T, l *SingleLang) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	dotFile(t, root, "pkg/demo/Demo.dot", "embeds data.txt\n")
	dotFile(t, root, "pkg/demo/data.txt", "payload\n")
	return l.GenerateRules(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"Demo.dot", "data.txt"},
	})
}

func TestGenerateExtendSeesFilesAndContents(t *testing.T) {
	var gotFiles []string
	var gotContent string
	l := extendedDotLang(func(r *rule.Rule, files []string, contents map[string][]byte) error {
		gotFiles = files
		gotContent = string(contents["Demo.dot"])
		r.SetAttr("data", []string{"data.txt"})
		return nil
	})
	result := generateExtended(t, l)
	if l.Failed() || len(result.Gen) != 1 {
		t.Fatalf("generated %d rules (failed=%v), want 1", len(result.Gen), l.Failed())
	}
	if got := strings.Join(result.Gen[0].AttrStrings("data"), ","); got != "data.txt" {
		t.Errorf("data = %q, want data.txt", got)
	}
	if strings.Join(gotFiles, ",") != "Demo.dot,data.txt" || gotContent != "embeds data.txt\n" {
		t.Errorf("hook saw files %v and content %q", gotFiles, gotContent)
	}
}

func TestGenerateExtendErrorRecordsAFailure(t *testing.T) {
	l := extendedDotLang(func(*rule.Rule, []string, map[string][]byte) error {
		return errors.New("embeds a missing file")
	})
	result := generateExtended(t, l)
	if !l.Failed() || len(result.Gen) != 0 || len(result.Imports) != 0 {
		t.Fatalf("generated %d rules (failed=%v), want 0 with a recorded failure", len(result.Gen), l.Failed())
	}
	l.AfterResolvingDeps(context.Background())
	msg := strings.Join(Messages(Errors.Take()), "\n")
	if !strings.Contains(msg, "dot: pkg/demo: embeds a missing file") {
		t.Fatalf("errors = %q, want the hook error", msg)
	}
}

func TestGenerateExtendSkipsHandwrittenMainFiles(t *testing.T) {
	for name, binary := range map[string]string{
		"srcs": `dot_binary(name = "tool", srcs = ["Tool.dot"])`,
		"main": `dot_binary(name = "tool", main = "Tool.dot")`,
	} {
		t.Run(name, func(t *testing.T) {
			var seen []string
			spec := dotSpec()
			spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
				return GenerateSingleDir(args, kinds, SingleDirSpec{
					LanguageName: dotLanguage,
					LibraryKind:  dotKind,
					IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
					DirName:      DirTargetName,
					DefinesMain:  func(content []byte) bool { return strings.HasPrefix(string(content), "main") },
					MainRule:     "dot_binary",
					ParseImports: func([]byte) []string { return nil },
					Extend: func(_ *rule.Rule, _ []string, contents map[string][]byte) error {
						for file := range contents {
							seen = append(seen, file)
						}
						return nil
					},
					Wrap: WrapImportSet,
				}, rep)
			}
			l := NewSingleLang(spec)
			root := t.TempDir()
			dotFile(t, root, "pkg/demo/Demo.dot", "graph\n")
			dotFile(t, root, "pkg/demo/Tool.dot", "main embeds tool.txt\n")
			dotFile(t, root, "pkg/demo/tool.txt", "payload\n")
			file, err := rule.LoadData(filepath.Join(root, "pkg/demo/BUILD.bazel"), "pkg/demo", []byte("load(\"@rules_dx//dot:defs.bzl\", \"dot_binary\")\n\n"+binary+"\n"))
			if err != nil {
				t.Fatal(err)
			}
			result := l.GenerateRules(language.GenerateArgs{
				Config:       &config.Config{RepoRoot: root},
				Dir:          filepath.Join(root, "pkg", "demo"),
				Rel:          "pkg/demo",
				File:         file,
				RegularFiles: []string{"Demo.dot", "Tool.dot", "tool.txt"},
			})
			if l.Failed() || len(result.Gen) != 1 {
				t.Fatalf("generated %d rules (failed=%v), want 1", len(result.Gen), l.Failed())
			}
			if got := strings.Join(result.Gen[0].AttrStrings("srcs"), ","); got != "Demo.dot" {
				t.Errorf("srcs = %q, want Demo.dot", got)
			}
			if strings.Join(seen, ",") != "Demo.dot" {
				t.Errorf("Extend saw %v, want only the library source Demo.dot", seen)
			}
		})
	}
}

func TestGenerateSingleFileRecordsAFailurePerPlan(t *testing.T) {
	cases := []struct {
		name    string
		files   map[string]string
		regular []string
		want    string
	}{
		{"readError", map[string]string{}, []string{"missing.dot"}, "read missing.dot"},
		{"emptyName", map[string]string{"pkg/demo/---.dot": ""}, []string{"---.dot"}, "empty target name"},
		{"collision", map[string]string{
			"pkg/demo/a-b.dot": "",
			"pkg/demo/a_b.dot": "",
		}, []string{"a-b.dot", "a_b.dot"}, "claimed by a-b.dot, a_b.dot"},
	}
	for _, tc := range cases {
		root := t.TempDir()
		for name, content := range tc.files {
			dotFile(t, root, name, content)
		}
		spec := dotSpec()
		spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
			return GenerateSingleFile(args, kinds, SingleFileSpec{
				LanguageName: dotLanguage,
				LibraryKind:  dotKind,
				IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
				TargetName: func(name string) (string, error) {
					trimmed := strings.TrimSuffix(path.Base(name), ".dot")
					if trimmed == "---" {
						return "", errors.New("empty target name")
					}
					return strings.ReplaceAll(trimmed, "-", "_"), nil
				},
				ParseImports: func([]byte, string) []ImportRef { return nil },
				Wrap:         WrapRefImportSet,
			}, rep)
		}
		l := NewSingleLang(spec)
		result := l.GenerateRules(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root},
			Dir:          filepath.Join(root, "pkg", "demo"),
			Rel:          "pkg/demo",
			RegularFiles: tc.regular,
		})
		if len(result.Gen) != 0 {
			t.Errorf("%s: generated %d rules, want none", tc.name, len(result.Gen))
		}
		if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, tc.want) {
			t.Errorf("%s: errors = %v, want %q", tc.name, l.errors, tc.want)
		}
	}
}

func TestFailRecordsErrors(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	if l.Failed() {
		t.Fatal("a fresh language reports failure")
	}
	l.Fail(InPackage("x"), "dot: %d", 7)
	if !l.Failed() {
		t.Fatal("Fail did not record an error")
	}
	if len(l.errors) != 1 || l.errors[0].Message != "dot: 7" {
		t.Fatalf("errors = %v", l.errors)
	}
}

func resolverConfig(t *testing.T, directives []rule.Directive) *config.Config {
	t.Helper()
	cfg := config.New()
	resolver := &resolve.Configurer{}
	resolver.RegisterFlags(nil, "update", cfg)
	if err := resolver.CheckFlags(nil, cfg); err != nil {
		t.Fatal(err)
	}
	resolver.Configure(cfg, "app", &rule.File{Directives: directives})
	return cfg
}

func resolverIndex(lang *SingleLang, entries ...struct {
	pkg  string
	name string
},
) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := lang.Kinds()[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, entry := range entries {
		r := rule.NewRule(dotKind, entry.name)
		r.SetAttr("srcs", []string{entry.name + ".dot"})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg))
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := newDotLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/b", "B"},
		struct{ pkg, name string }{"lib/a", "A"},
	)
	cfg := resolverConfig(t, nil)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"B", "A"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a:A,//lib/b:B" {
		t.Errorf("resolved deps = %q", got)
	}

	otherKind := rule.NewRule("filegroup", "other")
	l.Resolve(cfg, index, nil, otherKind, WrapImportSet([]string{"A"}), label.New("", "app", "other"))
	if otherKind.Attr("deps") != nil {
		t.Errorf("non-library resolution emitted deps = %v", otherKind.AttrStrings("deps"))
	}

	std := rule.NewRule(dotKind, "uses_std")
	l.Resolve(cfg, index, nil, std, WrapImportSet([]string{"dot.util.List"}), label.New("", "app", "uses_std"))
	if std.Attr("deps") != nil || len(l.errors) != 0 {
		t.Errorf("stdlib resolution = %v, errors = %v", std.AttrStrings("deps"), l.errors)
	}

	hand := rule.NewRule(dotKind, "hand")
	hand.SetAttr("deps", []string{":kept"})
	l.Resolve(cfg, index, nil, hand, WrapImportSet([]string{"A"}), label.New("", "app", "hand"))
	if got := strings.Join(hand.AttrStrings("deps"), ","); got != "//lib/a:A,:kept" {
		t.Errorf("merged deps = %q", got)
	}

	l.Resolve(cfg, index, nil, rule.NewRule(dotKind, "unknown"), WrapImportSet([]string{"Unknown"}), label.New("", "app", "unknown"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "unresolved import") {
		t.Errorf("unresolved errors = %v", l.errors)
	}
	if !strings.Contains(l.errors[0].Message, "add a local dot_library or an exact # gazelle:resolve mapping") {
		t.Errorf("unresolved error = %q, want the spec hint", l.errors[0].Message)
	}
	if !strings.Contains(l.errors[0].Message, `or add "# gazelle:dx_ignore_import dot Unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved error = %q, want the ignore remedy", l.errors[0].Message)
	}

	l.Resolve(cfg, index, nil, r, nil, label.New("", "app", "app"))
	if len(l.errors) != 1 {
		t.Errorf("a foreign raw value was not ignored: %v", l.errors)
	}
}

func TestResolveOverride(t *testing.T) {
	l := newDotLang()
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot Mapped //mapped:dep"}})
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapImportSet([]string{"Mapped"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//mapped:dep" {
		t.Errorf("override deps = %q", got)
	}
}

func TestResolveOverrideAndIgnoreConflict(t *testing.T) {
	l := newDotLang()
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot Mapped //mapped:dep"}})
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Mapped\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapImportSet([]string{"Mapped"}), label.New("", "app", "app"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "both an exact resolve mapping and ignore") {
		t.Errorf("conflict errors = %v", l.errors)
	}
	if r.Attr("deps") != nil {
		t.Errorf("conflicting import emitted deps = %v", r.AttrStrings("deps"))
	}
}

func TestResolveIgnore(t *testing.T) {
	l := newDotLang()
	l.Before(context.Background())
	cfg := resolverConfig(t, nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Dropped\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapImportSet([]string{"Dropped"}), label.New("", "app", "app"))
	if r.Attr("deps") != nil {
		t.Errorf("ignored import emitted deps = %v", r.AttrStrings("deps"))
	}
	l.AfterResolvingDeps(context.Background())
	if len(l.errors) != 0 {
		t.Errorf("ignore errors = %v", l.errors)
	}
}

func newJVMDotLang() *SingleLang {
	spec := dotSpec()
	spec.Candidates = JVMCandidates
	return NewSingleLang(spec)
}

func TestResolveJVMCandidates(t *testing.T) {
	l := newJVMDotLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/x", "com.x"},
		struct{ pkg, name string }{"lib/acme", "com.acme"},
	)
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot org.y //third_party:y"}})
	for _, tc := range []struct{ imp, want string }{
		{"com.x.runBlocking", "//lib/x:com.x"},
		{"com.x.Outer.Inner", "//lib/x:com.x"},
		{"com.x.*", "//lib/x:com.x"},
		{"org.y.Thing", "//third_party:y"},
		{"org.y.*", "//third_party:y"},
	} {
		r := rule.NewRule(dotKind, "app")
		l.Resolve(cfg, index, nil, r, WrapImportSet([]string{tc.imp}), label.New("", "app", "app"))
		if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
			t.Errorf("%s: deps = %q, want %q", tc.imp, got, tc.want)
		}
	}
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	for _, imp := range []string{"com.acme.lib.Client", "org.y.sub.Thing"} {
		l.Resolve(cfg, index, nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{imp}), label.New("", "app", "app"))
	}
	if len(l.errors) != 2 || !strings.Contains(l.errors[0].Message, `"com.acme.lib.Client"`) || !strings.Contains(l.errors[1].Message, `"org.y.sub.Thing"`) {
		t.Errorf("parent package errors = %v", l.errors)
	}
}

func TestResolveNoBareNameMatch(t *testing.T) {
	l := newJVMDotLang()
	index := resolverIndex(l, struct{ pkg, name string }{"lib/util", "Util"})
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot Mapped //mapped:dep"}})
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"com.x.Util", "com.x.Mapped"}), label.New("", "app", "app"))
	if r.Attr("deps") != nil {
		t.Errorf("bare names bound deps = %v", r.AttrStrings("deps"))
	}
	if len(l.errors) != 2 || !strings.Contains(l.errors[0].Message, `"com.x.Util"`) || !strings.Contains(l.errors[1].Message, `"com.x.Mapped"`) {
		t.Errorf("errors = %v", l.errors)
	}
}

func TestResolveBareNameIgnoreNoLongerMatches(t *testing.T) {
	l := newJVMDotLang()
	l.Before(context.Background())
	cfg := resolverConfig(t, nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Dropped\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	l.generated.Add("app")
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{"x.y.Dropped"}), label.New("", "app", "app"))
	l.AfterResolvingDeps(context.Background())
	msg := strings.Join(Messages(Errors.Take()), "\n")
	if !strings.Contains(msg, `unresolved import "x.y.Dropped"`) || !strings.Contains(msg, "stale # gazelle:dx_ignore_import dot Dropped") {
		t.Errorf("errors = %q", msg)
	}
}

func TestJVMCandidates(t *testing.T) {
	for _, tc := range []struct {
		in   string
		want []string
	}{
		{"a.b.c.X", []string{"a.b.c"}},
		{"com.a.Outer.Inner", []string{"com.a.Outer", "com.a"}},
		{"com.x.Obj.member", []string{"com.x.Obj", "com.x"}},
		{"com.x.runBlocking", []string{"com.x"}},
		{"a.b.c.*", []string{"a.b.c"}},
		{"p.*", []string{"p"}},
		{"org.mockito.Mockito.*", []string{"org.mockito.Mockito", "org.mockito"}},
		{"com.a.Outer.Inner.*", []string{"com.a.Outer.Inner", "com.a.Outer", "com.a"}},
		{"munit.FunSuite", []string{"munit"}},
		{"munit.FunSuite.*", []string{"munit.FunSuite", "munit"}},
		{"grades.helper", nil},
		{"Widget", nil},
		{".*", nil},
	} {
		if got := JVMCandidates(tc.in); !slices.Equal(got, tc.want) {
			t.Errorf("JVMCandidates(%q) = %v, want %v", tc.in, got, tc.want)
		}
	}
}

func TestResolveSkipsTheFromLabel(t *testing.T) {
	l := newDotLang()
	index := resolverIndex(l, struct{ pkg, name string }{"app", "app"})
	cfg := resolverConfig(t, nil)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"app"}), label.New("", "app", "app"))
	if r.Attr("deps") != nil || len(l.errors) != 0 {
		t.Errorf("self import = %v, errors = %v", r.AttrStrings("deps"), l.errors)
	}
}

func TestResolveAmbiguousFails(t *testing.T) {
	l := newDotLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/one", "Dup"},
		struct{ pkg, name string }{"lib/two", "Dup"},
	)
	cfg := resolverConfig(t, nil)
	l.Resolve(cfg, index, nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{"Dup"}), label.New("", "app", "app"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "ambiguous import") {
		t.Errorf("ambiguous errors = %v", l.errors)
	}
	if len(l.errors) == 1 && !strings.Contains(l.errors[0].Message, `; add "# gazelle:resolve dot Dup <label>" to app/BUILD.bazel`) {
		t.Errorf("ambiguous error = %q, want the resolve remedy", l.errors[0].Message)
	}
}

func TestResolveAmbiguousIncludingTheFromLabelIsSelf(t *testing.T) {
	l := newDotLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"app", "Dup"},
		struct{ pkg, name string }{"lib/two", "Dup"},
	)
	cfg := resolverConfig(t, nil)
	r := rule.NewRule(dotKind, "Dup")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"Dup"}), label.New("", "app", "Dup"))
	if r.Attr("deps") != nil || len(l.errors) != 0 {
		t.Errorf("self ambiguity = %v, errors = %v", r.AttrStrings("deps"), l.errors)
	}
}

func TestResolveSharedBasenamesStayIndependent(t *testing.T) {
	spec := dotSpec()
	spec.PathIdentity = true
	spec.Identity = func(name string) string { return strings.TrimSuffix(path.Base(name), ".dot") }
	l := NewSingleLang(spec)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return l })
	for _, pkg := range []string{"a", "b"} {
		r := rule.NewRule(dotKind, "util")
		r.SetAttr("srcs", []string{"util.dot"})
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(pkg, "BUILD.bazel"), pkg))
	}
	index.Finish()
	r := rule.NewRule(dotKind, "app")
	l.Resolve(resolverConfig(t, nil), index, nil, r, WrapImportSet([]string{"a/util", "b/util"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//a:util,//b:util" {
		t.Errorf("deps = %q, want //a:util,//b:util", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v", l.errors)
	}
}

func TestResolveLookupsOrder(t *testing.T) {
	spec := dotSpec()
	spec.Lookups = func(pkg, name string) []string { return []string{pkg + "_" + name, name} }
	l := NewSingleLang(spec)
	l.Before(context.Background())
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/local", "app_Util"},
		struct{ pkg, name string }{"lib/root", "Util"},
		struct{ pkg, name string }{"lib/root", "Other"},
	)
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot app_Mapped //mapped:dep"}})
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Dropped\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"Util", "Other", "Mapped", "Dropped"}), label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/local:app_Util,//lib/root:Other,//mapped:dep" {
		t.Errorf("deps = %q", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v", l.errors)
	}

	plain := newDotLang()
	p := rule.NewRule(dotKind, "app")
	plain.Resolve(resolverConfig(t, nil), resolverIndex(plain, struct{ pkg, name string }{"lib/local", "app_Util"}), nil, p, WrapImportSet([]string{"Util"}), label.New("", "app", "app"))
	if p.Attr("deps") != nil || len(plain.errors) != 1 || !strings.Contains(plain.errors[0].Message, "unresolved import") {
		t.Errorf("nil Lookups deps = %v, errors = %v", p.AttrStrings("deps"), plain.errors)
	}
}

func TestOptInFieldsSplitLoadsAndIndexExtraKinds(t *testing.T) {
	spec := dotSpec()
	spec.ExtraKinds = []string{"dot_extra", "dot_gpu"}
	spec.KindDefs = map[string]string{"dot_gpu": "gpu:defs.bzl"}
	spec.IndexKinds = []string{"dot_gpu"}
	spec.IsIndexSource = func(name string) bool { return strings.HasSuffix(name, ".gdot") }
	spec.Directives = []string{"dot_custom"}
	var gotRel, gotValue string
	spec.ConfigureExt = func(_ *config.Config, rel string, f *rule.File, _ Reporter) {
		gotRel = rel
		for _, d := range f.Directives {
			if d.Key == "dot_custom" {
				gotValue = d.Value
			}
		}
	}
	l := NewSingleLang(spec)

	loads := l.Loads()
	if len(loads) != 2 || loads[0].Name != "@rules_dx//dot:defs.bzl" || strings.Join(loads[0].Symbols, ",") != "dot_library,dot_extra" ||
		loads[1].Name != "@rules_dx//gpu:defs.bzl" || strings.Join(loads[1].Symbols, ",") != "dot_gpu" {
		t.Errorf("loads = %+v", loads)
	}
	if got := strings.Join(l.KnownDirectives(), ","); got != "dx_ignore_import,dot_custom" {
		t.Errorf("directives = %q", got)
	}
	l.Configure(config.New(), "pkg", &rule.File{Directives: []rule.Directive{{Key: "dot_custom", Value: "v"}}})
	if gotRel != "pkg" || gotValue != "v" {
		t.Errorf("ConfigureExt saw rel=%q value=%q", gotRel, gotValue)
	}

	gpu := rule.NewRule("dot_gpu", "g")
	gpu.SetAttr("srcs", []string{"a.dot", "b.gdot"})
	if got := l.Imports(&config.Config{}, gpu, nil); len(got) != 1 || got[0].Imp != "b.gdot" {
		t.Errorf("extra kind imports = %+v, want only b.gdot", got)
	}
	extra := rule.NewRule("dot_extra", "e")
	extra.SetAttr("srcs", []string{"a.dot"})
	if got := l.Imports(&config.Config{}, extra, nil); got != nil {
		t.Errorf("unindexed kind imports = %+v", got)
	}
}

func TestGenerateStripsBOM(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "pkg/demo/Demo.dot", "\xEF\xBB\xBFimport x")
	var seen []byte
	args := language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "demo"),
		Rel:          "pkg/demo",
		RegularFiles: []string{"Demo.dot"},
	}
	isSource := func(name string) bool { return HasExt(name, []string{".dot"}) }
	dirSpec := SingleDirSpec{
		LanguageName: dotLanguage,
		LibraryKind:  dotKind,
		IsSource:     isSource,
		DirName:      DirTargetName,
		DefinesMain:  func([]byte) bool { return false },
		ParseImports: func(content []byte) []string { seen = content; return nil },
		Wrap:         WrapImportSet,
	}
	GenerateSingleDir(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, dirSpec, NewSingleLang(dotSpec()))
	if string(seen) != "import x" {
		t.Errorf("GenerateSingleDir content = %q, want the BOM stripped", seen)
	}
	seen = nil
	fileSpec := SingleFileSpec{
		LanguageName: dotLanguage,
		LibraryKind:  dotKind,
		IsSource:     isSource,
		TargetName:   func(name string) (string, error) { return strings.TrimSuffix(name, ".dot"), nil },
		ParseImports: func(content []byte, _ string) []ImportRef { seen = content; return nil },
		Wrap:         WrapRefImportSet,
	}
	GenerateSingleFile(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, fileSpec, NewSingleLang(dotSpec()))
	if string(seen) != "import x" {
		t.Errorf("GenerateSingleFile content = %q, want the BOM stripped", seen)
	}
}

func TestGenerateRootHint(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "Root.dot", "nothing\n")
	dotFile(t, root, "pkg/x/X.dot", "nothing\n")
	cases := []struct {
		hint, rel, want string
	}{
		{"from-manifest", "", "from_manifest"},
		{"---", "", "demo_repo"},
		{"", "", "demo_repo"},
	}
	for _, tc := range cases {
		spec := SingleDirSpec{
			LanguageName: dotLanguage,
			LibraryKind:  dotKind,
			IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
			DirName:      DirTargetName,
			RootHint:     func(language.GenerateArgs) string { return tc.hint },
			DefinesMain:  func([]byte) bool { return false },
			ParseImports: func([]byte) []string { return nil },
			Wrap:         WrapImportSet,
		}
		result := GenerateSingleDir(language.GenerateArgs{
			Config:       &config.Config{RepoRoot: root, RepoName: "demo-repo"},
			Dir:          root,
			RegularFiles: []string{"Root.dot"},
		}, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, spec, NewSingleLang(dotSpec()))
		if len(result.Gen) != 1 || result.Gen[0].Name() != tc.want {
			t.Fatalf("hint %q: generated %+v, want %s", tc.hint, result.Gen, tc.want)
		}
	}
	spec := SingleDirSpec{
		LanguageName: dotLanguage,
		LibraryKind:  dotKind,
		IsSource:     func(name string) bool { return HasExt(name, []string{".dot"}) },
		DirName:      DirTargetName,
		RootHint:     func(language.GenerateArgs) string { t.Fatal("RootHint called for a subpackage"); return "" },
		DefinesMain:  func([]byte) bool { return false },
		ParseImports: func([]byte) []string { return nil },
		Wrap:         WrapImportSet,
	}
	result := GenerateSingleDir(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          filepath.Join(root, "pkg", "x"),
		Rel:          "pkg/x",
		RegularFiles: []string{"X.dot"},
	}, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, spec, NewSingleLang(dotSpec()))
	if len(result.Gen) != 1 || result.Gen[0].Name() != "x" {
		t.Fatalf("subpackage: generated %+v, want x", result.Gen)
	}
}

func resolveConfig(t *testing.T, root, directives string) *config.Config {
	t.Helper()
	cfg := config.New()
	cfg.RepoRoot = root
	resolver := &resolve.Configurer{}
	resolver.RegisterFlags(nil, "update", cfg)
	if err := resolver.CheckFlags(nil, cfg); err != nil {
		t.Fatal(err)
	}
	f, err := rule.LoadData("BUILD.bazel", "", []byte(directives))
	if err != nil {
		t.Fatal(err)
	}
	resolver.Configure(cfg, "pkg/demo", f)
	return cfg
}

func TestMappedByOverride(t *testing.T) {
	cfg := resolveConfig(t, t.TempDir(), "# gazelle:resolve dot dot.Mapped //third_party:mapped\n# gazelle:resolve dot dot.pkg //third_party:pkg\n")
	candidates := JVMCandidates
	for _, tc := range []struct {
		name string
		cfg  *config.Config
		cand func(string) []string
		want bool
	}{
		{"dot.Mapped", cfg, nil, true},
		{"dot.Other", cfg, nil, false},
		{"dot.pkg.Bare", cfg, nil, false},
		{"dot.pkg.Bare", cfg, candidates, true},
		{"dot.pkg.sub.Bare", cfg, candidates, false},
		{"dot.Mapped", &config.Config{}, nil, false},
		{"dot.Mapped", nil, nil, false},
	} {
		if got := mappedByOverride(tc.cfg, dotLanguage, tc.cand, tc.name); got != tc.want {
			t.Errorf("mappedByOverride(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestGeneratorsKeepMappedStdLibRoots(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "pkg/demo/Demo.dot", "x\n")
	parse := func([]byte) []string { return []string{"dot.Mapped", "dot.Plain"} }
	for _, tc := range []struct {
		name       string
		directives string
		want       []string
	}{
		{"mapped", "# gazelle:resolve dot dot.Mapped //third_party:mapped\n", []string{"dot.Mapped"}},
		{"unmapped", "", nil},
	} {
		cfg := resolveConfig(t, root, tc.directives)
		args := language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, "pkg", "demo"), Rel: "pkg/demo", RegularFiles: []string{"Demo.dot"}}
		single := GenerateSingleDir(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, SingleDirSpec{
			LanguageName: dotLanguage, LibraryKind: dotKind, IsSource: isDot2,
			DirName: DirTargetName, DefinesMain: func([]byte) bool { return false },
			ParseImports: parse, IsStdLib: isDotStdLib, Wrap: WrapImportSet,
		}, newDotLang())
		file := GenerateSingleFile(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, SingleFileSpec{
			LanguageName: dotLanguage, LibraryKind: dotKind, IsSource: isDot2,
			TargetName:   func(name string) (string, error) { return strings.TrimSuffix(name, ".dot"), nil },
			ParseImports: func(c []byte, _ string) []ImportRef { return bareRefs(parse(c)) }, IsStdLib: isDotStdLib,
			Wrap: func(refs []ImportRef) any { return WrapImportSet(RefRoots(refs)) },
		}, newDotLang())
		for kind, res := range map[string]language.GenerateResult{"dir": single, "file": file} {
			if len(res.Imports) != 1 {
				t.Fatalf("%s/%s: imports = %v", tc.name, kind, res.Imports)
			}
			got, _ := UnwrapImportSet(res.Imports[0])
			if strings.Join(got, ",") != strings.Join(tc.want, ",") {
				t.Errorf("%s/%s: imports = %v, want %v", tc.name, kind, got, tc.want)
			}
		}
	}
}

func isDot2(name string) bool { return HasExt(name, []string{".dot"}) }

func TestResolveSingleLetsAMappingBeatStdLib(t *testing.T) {
	for _, tc := range []struct {
		name       string
		directives string
		want       []string
	}{
		{"mapped", "# gazelle:resolve dot dot.Mapped //third_party:mapped\n", []string{"//third_party:mapped"}},
		{"unmapped", "", nil},
	} {
		cfg := resolveConfig(t, t.TempDir(), tc.directives)
		l := newDotLang()
		l.Before(context.Background())
		index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return nil })
		r := rule.NewRule(dotKind, "app")
		l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"dot.Mapped"}), label.New("", "pkg", "app"))
		if l.Failed() {
			t.Errorf("%s: reported %v", tc.name, l.errors)
		}
		got := r.AttrStrings("deps")
		if strings.Join(got, ",") != strings.Join(tc.want, ",") {
			t.Errorf("%s: deps = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestCoveredBinary(t *testing.T) {
	kinds := map[string]rule.KindInfo{"bin": LibraryKindInfo(), "lib": LibraryKindInfo()}
	args := ownerArgs(t, `bin(name = "main_bin", main = "main.py")

bin(name = "hello", main = "main.py")

bin(name = "by_srcs", srcs = ["only.py"])

lib(name = "tool", main = "tool.py")
`, nil)
	for _, tc := range []struct {
		name, want, src string
		covered         bool
	}{
		{"another binary has it", "main_bin", "main.py", true},
		{"another binary has it as its only source", "only_bin", "only.py", true},
		{"only the binary itself has it", "by_srcs", "only.py", false},
		{"only a library has it", "tool_bin", "tool.py", false},
		{"nothing has it", "x_bin", "x.py", false},
	} {
		if got := CoveredBinary(args, kinds, "bin", tc.want, tc.src); got != tc.covered {
			t.Errorf("%s: covered = %v, want %v", tc.name, got, tc.covered)
		}
	}
	args.File.Rules = args.File.Rules[:1]
	if CoveredBinary(args, kinds, "bin", "main_bin", "main.py") {
		t.Error("a removed binary covers main.py")
	}
	args.File = nil
	if CoveredBinary(args, kinds, "bin", "main_bin", "main.py") {
		t.Error("no BUILD file covers main.py")
	}
}

func TestMergeStaleOwned(t *testing.T) {
	file, err := rule.LoadData("pkg/BUILD.bazel", "pkg", []byte(`dot_library(name = "kept")

dot_library(name = "stale")

dot_library(name = "handwritten", srcs = ["tool.dot"])

filegroup(name = "other")
`))
	if err != nil {
		t.Fatal(err)
	}
	kinds := map[string]rule.KindInfo{dotKind: LibraryKindInfo()}
	gen := language.GenerateResult{Gen: []*rule.Rule{rule.NewRule(dotKind, "kept")}}
	empties := func(result language.GenerateResult) string {
		var names []string
		for _, r := range result.Empty {
			names = append(names, r.Kind()+":"+r.Name())
		}
		return strings.Join(names, ",")
	}
	owns := func(r *rule.Rule) bool { return len(r.AttrStrings("srcs")) == 0 }
	if got := empties(MergeStaleOwned(language.GenerateArgs{File: file, Rel: "pkg", Dir: "pkg"}, gen, kinds, owns)); got != "dot_library:stale" {
		t.Errorf("MergeStaleOwned empties = %q, want only the owned stale rule", got)
	}
	want := "dot_library:stale,dot_library:handwritten"
	if got := empties(MergeStaleOwned(language.GenerateArgs{File: file, Rel: "pkg", Dir: "pkg"}, gen, kinds, nil)); got != want {
		t.Errorf("MergeStaleOwned(nil) empties = %q, want %q", got, want)
	}
	if got := empties(MergeStaleOwned(language.GenerateArgs{File: file, Rel: "pkg", Dir: "pkg"}, gen, kinds, nil)); got != want {
		t.Errorf("MergeStaleOwned empties = %q, want %q", got, want)
	}
}

func TestMergeStaleOwnedKeepsRulesWithOtherSources(t *testing.T) {
	kinds := map[string]rule.KindInfo{dotKind: LibraryKindInfo()}
	for name, tc := range map[string]struct {
		parent, directives, macro, srcs string
		stale                           bool
	}{
		"missing file":                  {srcs: `["gone.dot"]`, stale: true},
		"excluded file":                 {directives: "# gazelle:exclude dirty.*\n", srcs: `["dirty.dot"]`},
		"excluded at any depth":         {directives: "# gazelle:exclude **/dirty.*\n", srcs: `["sub/dirty.dot"]`},
		"excluded directory":            {directives: "# gazelle:exclude sub\n", srcs: `["sub/dirty.dot"]`},
		"excluded by the parent":        {parent: "# gazelle:exclude **/*.{gen,dot}\n", srcs: `["dirty.dot"]`},
		"absolute path":                 {directives: "# gazelle:exclude dirty.*\n", srcs: `["/gone.dot"]`, stale: true},
		"another file excluded":         {parent: "# gazelle:exclude dirty.dot\n", srcs: `["dirty.dot"]`, stale: true},
		"select":                        {srcs: `select({"//conditions:default": ["@ext//:lib.a"]})`},
		"label in another package":      {srcs: `["//gen:a.dot"]`},
		"label in another repository":   {srcs: `["@gen//:a.dot"]`},
		"output of a sibling":           {srcs: `["made.dot"]`},
		"label of a sibling's output":   {srcs: `["//pkg:made.dot"]`},
		"label of a sibling":            {srcs: `[":make"]`},
		"label of an undeclared file":   {srcs: `[":macro.dot"]`},
		"file that a macro may write":   {macro: "generate(name = \"gen\")\n", srcs: `["gone.dot"]`},
		"label of an undeclared target": {srcs: `[":macro"]`},
	} {
		t.Run(name, func(t *testing.T) {
			parent, err := rule.LoadData("BUILD.bazel", "", []byte(tc.parent))
			if err != nil {
				t.Fatal(err)
			}
			file, err := rule.LoadData("pkg/BUILD.bazel", "pkg", []byte(tc.directives+tc.macro+`genrule(name = "make", outs = ["made.dot"])
dot_library(name = "handwritten", srcs = `+tc.srcs+`)
`))
			if err != nil {
				t.Fatal(err)
			}
			root := config.New()
			ConfigureExcludes(root, "", parent)
			cfg := root.Clone()
			ConfigureExcludes(cfg, "pkg", file)
			args := language.GenerateArgs{Config: cfg, Dir: t.TempDir(), Rel: "pkg", File: file}
			result := MergeStaleOwned(args, language.GenerateResult{}, kinds, OwnsByName(args, ""))
			if stale := len(result.Empty) == 1; stale != tc.stale {
				t.Errorf("stale = %v, want %v", stale, tc.stale)
			}
			named := NewEntries(args, kinds).onlyExcludedSources(file.Rules[1])
			if named != strings.HasPrefix(name, "excluded ") {
				t.Errorf("only excluded sources = %v", named)
			}
		})
	}
}

func TestGenerateKeepsGeneratedSources(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "pkg/a.dot", "")
	file, err := rule.LoadData(filepath.Join(root, "pkg/BUILD.bazel"), "pkg", []byte(`genrule(name = "make", outs = ["made.dot"])
dot_library(name = "other")
dot_library(
    name = "pkg",
    srcs = [":a.dot", "gone.dot", "made.dot", ":made.dot", ":make", ":macro", ":other", "//gen:b.dot", "@gen//:c.dot"],
)
`))
	if err != nil {
		t.Fatal(err)
	}
	l := newDotLang()
	cfg := config.New()
	cfg.RepoRoot = root
	result := l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, "pkg"), Rel: "pkg", File: file, RegularFiles: []string{"a.dot"}})
	if len(result.Gen) != 1 {
		t.Fatalf("generated %d rules: %v", len(result.Gen), l.Errors())
	}
	want := []string{"a.dot", "made.dot", ":make", ":macro", "//gen:b.dot", "@gen//:c.dot"}
	if got := result.Gen[0].AttrStrings("srcs"); !slices.Equal(got, want) {
		t.Errorf("srcs = %v, want %v", got, want)
	}
}

func TestImportsIndexesEverySource(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"a.dot", "b.dot", "c.txt", "sub/d.dot", "nested/e.dot", "nested/BUILD.bazel"} {
		dotFile(t, root, "pkg/"+name, "")
	}
	for srcs, want := range map[string][]string{
		`[":a.dot", "//pkg:b.dot", "//gen:c.dot"]`:                                   {"a", "b"},
		`glob(["*.dot"])`:                                                            {"a", "b"},
		`glob(["**/*.dot"], exclude = ["a.*"])`:                                      {"b", "d"},
		`glob(include = ["{a,b}.dot"], allow_empty = True) + ["x.dot"]`:              {"a", "b", "x"},
		`["a.dot"] + select({"//os:windows": ["w.dot"], "//os:mac": glob(["b.*"])})`: {"a", "w", "b"},
	} {
		file, err := rule.LoadData(filepath.Join(root, "pkg/BUILD.bazel"), "pkg", []byte(`dot_library(name = "a", srcs = `+srcs+`)`))
		if err != nil {
			t.Fatal(err)
		}
		var got []string
		for _, spec := range newDotLang().Imports(config.New(), file.Rules[0], file) {
			got = append(got, spec.Imp)
		}
		if !slices.Equal(got, want) {
			t.Errorf("srcs = %s: imports = %v, want %v", srcs, got, want)
		}
	}
}

func TestKeepSelects(t *testing.T) {
	expr := func(src string) build.Expr {
		file, err := build.ParseBuild("BUILD", []byte("x = "+src))
		if err != nil {
			t.Fatal(err)
		}
		return MustAs[*build.AssignExpr](file.Stmt[0]).RHS
	}
	const onWindows = `select({"//os:windows": ["w.dot", "//pkg:v.dot"]})`
	for old, want := range map[string]string{
		`["a.dot", "old.dot"]`:                `["a.dot", "v.dot", "w.dot"]`,
		`["a.dot", "old.dot"] + ` + onWindows: `["a.dot"] + ` + onWindows,
		onWindows:                             `["a.dot"] + ` + onWindows,
		onWindows + ` + (["old.dot"])`:        `["a.dot"] + ` + onWindows,
		`glob(["*.dot"])`:                     `glob(["*.dot"])`,
		`SRCS + ` + onWindows:                 `SRCS + ` + onWindows,
		`["a.dot"] + selects.with_or({"//os:mac": ["w.dot"]})`: `["a.dot", "v.dot"] + selects.with_or({"//os:mac": ["w.dot"]})`,
	} {
		merged := KeepSelects(label.New("", "pkg", "app"), []string{"a.dot", "v.dot", "w.dot"}).Merge(expr(old))
		if got, formatted := build.FormatString(merged), build.FormatString(expr(want)); got != formatted {
			t.Errorf("merging into %s gave %s, want %s", old, got, formatted)
		}
	}
}

func bareRefs(names []string) []ImportRef {
	var refs []ImportRef
	for _, name := range names {
		refs = append(refs, ImportRef{Spec: name, Root: name})
	}
	return refs
}

type fakeIndexLang struct {
	name, kind string
}

func (f fakeIndexLang) Name() string { return f.name }

func (f fakeIndexLang) Imports(_ *config.Config, r *rule.Rule, _ *rule.File) []resolve.ImportSpec {
	var specs []resolve.ImportSpec
	for _, imp := range r.AttrStrings("imp") {
		specs = append(specs, resolve.ImportSpec{Lang: f.name, Imp: imp})
	}
	return specs
}

func (fakeIndexLang) Embeds(*rule.Rule, label.Label) []label.Label { return nil }

func (fakeIndexLang) Resolve(*config.Config, *resolve.RuleIndex, *repo.RemoteCache, *rule.Rule, any, label.Label) {
}

var (
	fakeTS = fakeIndexLang{name: "typescript", kind: "ts_project"}
	fakeJS = fakeIndexLang{name: "javascript", kind: "js_library"}
)

func newWebDotLang() *SingleLang {
	spec := dotSpec()
	spec.PathIdentity = true
	spec.IsStdLib = IsNodeBuiltin
	spec.Find = componentFind(dotLanguage)
	return NewSingleLang(spec)
}

type indexEntry struct{ kind, pkg, name, imp string }

func fallbackIndex(lang *SingleLang, entries ...indexEntry) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		switch r.Kind() {
		case dotKind:
			return lang
		case fakeTS.kind:
			return fakeTS
		case fakeJS.kind:
			return fakeJS
		}
		return nil
	})
	for _, e := range entries {
		r := rule.NewRule(e.kind, e.name)
		if e.kind == dotKind {
			r.SetAttr("srcs", []string{e.name + ".dot"})
		} else {
			r.SetAttr("imp", []string{e.imp})
		}
		index.AddRule(config.New(), r, rule.EmptyFile(filepath.Join(e.pkg, "BUILD.bazel"), e.pkg))
	}
	index.Finish()
	return index
}

func relRef(root, moduleExt, ext string) ImportRef {
	return ImportRef{Spec: "./" + path.Base(root) + moduleExt + ext, Root: root, Ext: ext, ModuleExt: moduleExt, Relative: true}
}

func resolveRefs(t *testing.T, l *SingleLang, cfg *config.Config, ix *resolve.RuleIndex, refs ...ImportRef) []string {
	t.Helper()
	r := rule.NewRule(dotKind, "main")
	l.Resolve(cfg, ix, nil, r, WrapRefImportSet(refs), label.New("", "app", "main"))
	return r.AttrStrings("deps")
}

func TestResolveRelativeFindsTypescript(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "app", "store", "app/store"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/store", ".ts", ""))
	if strings.Join(got, ",") != ":store" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveRelativeFindsJavascript(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeJS.kind, "lib", "util", "lib/util"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("lib/util", ".js", ""))
	if strings.Join(got, ",") != "//lib:util" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveScriptUsesIndexCandidate(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "app/lib", "lib", "app/lib/index"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/lib", "", ""))
	if strings.Join(got, ",") != "//app/lib" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveTSExtSkipsOwnIndex(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l,
		indexEntry{dotKind, "app", "store", ""},
		indexEntry{fakeTS.kind, "app", "store_ts", "app/store"},
	)
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/store", ".ts", ""))
	if strings.Join(got, ",") != ":store_ts" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveNoExtPrefersOwn(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l,
		indexEntry{dotKind, "app", "store", ""},
		indexEntry{fakeTS.kind, "app", "store_ts", "app/store"},
	)
	for _, ext := range []string{"", ".dot"} {
		got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/store", ext, ""))
		if strings.Join(got, ",") != ":store" || len(l.errors) != 0 {
			t.Errorf("ext %q: deps = %v, errors = %v", ext, got, l.errors)
		}
	}
}

func TestResolveAmbiguousAcrossScripts(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l,
		indexEntry{fakeTS.kind, "app", "store_ts", "app/store"},
		indexEntry{fakeJS.kind, "app", "store_js", "app/store"},
	)
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/store", "", ""))
	if len(got) != 0 || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "ambiguous import") {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveScriptOverride(t *testing.T) {
	l := newWebDotLang()
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "typescript app/store //mapped:store"}})
	got := resolveRefs(t, l, cfg, fallbackIndex(l), relRef("app/store", ".ts", ""))
	if strings.Join(got, ",") != "//mapped:store" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveOwnOverrideBeatsScripts(t *testing.T) {
	l := newWebDotLang()
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot app/store //own:store"}})
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "app", "store", "app/store"})
	got := resolveRefs(t, l, cfg, ix, relRef("app/store", ".ts", ""))
	if strings.Join(got, ",") != "//own:store" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveAssetMissIsSkipped(t *testing.T) {
	l := newWebDotLang()
	got := resolveRefs(t, l, resolverConfig(t, nil), fallbackIndex(l), relRef("app/app.css", "", ".css"))
	if len(got) != 0 || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveAssetHitAddsDep(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "app", "styles", "app/app.css"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, relRef("app/app.css", "", ".css"))
	if strings.Join(got, ",") != ":styles" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestResolveRelativeIgnoreMarksUsed(t *testing.T) {
	for _, ref := range []ImportRef{relRef("app/gone", ".ts", ""), relRef("app/gone.css", "", ".css")} {
		l := newWebDotLang()
		l.Before(context.Background())
		cfg := resolverConfig(t, nil)
		file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot "+ref.Root+"\n"))
		if err != nil {
			t.Fatal(err)
		}
		l.Configure(cfg, "app", file)
		if got := resolveRefs(t, l, cfg, fallbackIndex(l), ref); len(got) != 0 {
			t.Errorf("%s: deps = %v", ref.Root, got)
		}
		l.AfterResolvingDeps(context.Background())
		if len(l.errors) != 0 {
			t.Errorf("%s: errors = %v", ref.Root, l.errors)
		}
	}
}

func TestResolveRelativeNodeNameIsNotStdlib(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "", "fs", "fs"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, ImportRef{Spec: "./fs", Root: "fs", Relative: true})
	if strings.Join(got, ",") != "//:fs" || len(l.errors) != 0 {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
	l = newWebDotLang()
	resolveRefs(t, l, resolverConfig(t, nil), fallbackIndex(l), ImportRef{Spec: "./fs", Root: "fs", Relative: true})
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "unresolved import") {
		t.Errorf("errors = %v, want unresolved", l.errors)
	}
}

func TestResolveBareRefFindsScripts(t *testing.T) {
	l := newWebDotLang()
	ix := fallbackIndex(l, indexEntry{fakeTS.kind, "", "react", "react"})
	got := resolveRefs(t, l, resolverConfig(t, nil), ix, ImportRef{Spec: "react", Root: "react"}, ImportRef{Spec: "gone", Root: "gone"}, ImportRef{Spec: "fs", Root: "fs"})
	if strings.Join(got, ",") != "//:react" || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, `unresolved import "gone"`) {
		t.Errorf("deps = %v, errors = %v", got, l.errors)
	}
}

func TestGenerateSingleFileKeepsRelativeNodeName(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "main.dot", "")
	args := language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, Rel: "", RegularFiles: []string{"main.dot"}}
	result := GenerateSingleFile(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, SingleFileSpec{
		LanguageName: dotLanguage, LibraryKind: dotKind, IsSource: isDot2,
		TargetName: func(name string) (string, error) { return strings.TrimSuffix(name, ".dot"), nil },
		ParseImports: func([]byte, string) []ImportRef {
			return []ImportRef{{Spec: "fs", Root: "fs"}, {Spec: "./fs", Root: "fs", Relative: true}, {Spec: "./fs.ts", Root: "fs", ModuleExt: ".ts", Relative: true}}
		},
		IsStdLib: IsNodeBuiltin,
		Wrap:     WrapRefImportSet,
	}, newWebDotLang())
	if len(result.Imports) != 1 {
		t.Fatalf("imports = %v", result.Imports)
	}
	got, _ := UnwrapRefImportSet(result.Imports[0])
	want := []ImportRef{{Spec: "./fs", Root: "fs", Relative: true}, {Spec: "./fs.ts", Root: "fs", ModuleExt: ".ts", Relative: true}}
	if !slices.Equal(got, want) {
		t.Errorf("imports = %+v, want %+v", got, want)
	}
}

func TestWrapAndUnwrapRefImportSet(t *testing.T) {
	refs := []ImportRef{{Spec: "./a.ts", Root: "a", ModuleExt: ".ts", Relative: true}, {Spec: "b", Root: "b"}}
	got, ok := UnwrapRefImportSet(WrapRefImportSet(refs))
	if !ok || !slices.Equal(got, refs) {
		t.Errorf("round trip = %+v, %v", got, ok)
	}
	if _, unwrapped := UnwrapRefImportSet(WrapImportSet([]string{"a"})); unwrapped {
		t.Error("UnwrapRefImportSet accepted an ImportSet")
	}
	if _, unwrapped := UnwrapImportSet(WrapRefImportSet(refs)); unwrapped {
		t.Error("UnwrapImportSet accepted a RefImportSet")
	}
	if got := (RefImportSet{Refs: refs}).Roots(); !slices.Equal(got, []string{"a", "b"}) {
		t.Errorf("Roots = %v", got)
	}
}

func TestResolveSelfOverrideSkipped(t *testing.T) {
	l := newDotLang()
	cfg := resolverConfig(t, []rule.Directive{{Key: "resolve", Value: "dot dot Self //app:app"}})
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapImportSet([]string{"Self"}), label.New("", "app", "app"))
	if r.Attr("deps") != nil || len(l.errors) != 0 {
		t.Errorf("self override deps = %v, errors = %v", r.AttrStrings("deps"), l.errors)
	}
}

func TestResolveSkipDep(t *testing.T) {
	l := newJVMDotLang()
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/a", "A"},
		struct{ pkg, name string }{"lib/b", "B"},
		struct{ pkg, name string }{"lib/x", "com.x"},
	)
	cfg := resolverConfig(t, []rule.Directive{
		{Key: "resolve", Value: "dot dot Mapped //skip:mapped"},
		{Key: "resolve", Value: "dot dot org.y //skip:y"},
	})
	from := label.New("", "app", "app")
	skipped := []label.Label{
		label.New("", "skip", "mapped"),
		label.New("", "skip", "y"),
		label.New("", "lib/a", "A"),
		label.New("", "lib/x", "com.x"),
	}
	r := rule.NewRule(dotKind, "app")
	spec := l.ResolveSpecFor(cfg, r, from)
	spec.SkipDep = func(dep label.Label) bool { return slices.Contains(skipped, dep) }
	ResolveSingle(cfg, index, r, WrapImportSet([]string{"Mapped", "org.y.Thing", "A", "B", "com.x.Thing"}), from, spec)
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/b:B" {
		t.Errorf("deps = %q, want only //lib/b:B", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v", l.errors)
	}
}

func TestResolveAmbiguousImportPrefersExistingDep(t *testing.T) {
	for _, tc := range []struct {
		name, existing, directive, want string
		failures                        int
	}{
		{name: "no dep", failures: 1},
		{name: "unrelated dep", existing: "//lib/c:Shared", want: "//lib/c:Shared", failures: 1},
		{name: "dep on one match", existing: "//lib/a:Shared", want: "//lib/a:Shared"},
		{name: "dep with repo name", existing: "@demo_repo//lib/a:Shared", want: "@demo_repo//lib/a:Shared"},
		{name: "resolve adds another", existing: "//lib/a:Shared", directive: "dot dot Shared //lib/b:Shared", want: "//lib/a:Shared,//lib/b:Shared"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l := newDotLang()
			index := resolverIndex(l, struct{ pkg, name string }{"lib/a", "Shared"}, struct{ pkg, name string }{"lib/b", "Shared"})
			var directives []rule.Directive
			if tc.directive != "" {
				directives = append(directives, rule.Directive{Key: "resolve", Value: tc.directive})
			}
			r := rule.NewRule(dotKind, "app")
			if tc.existing != "" {
				r.SetAttr("deps", []string{tc.existing})
			}
			cfg := resolverConfig(t, directives)
			cfg.RepoRoot = t.TempDir()
			for _, pkg := range []string{"lib/a", "lib/b", "lib/c"} {
				if err := os.MkdirAll(filepath.Join(cfg.RepoRoot, pkg), 0o755); err != nil {
					t.Fatal(err)
				}
			}
			l.Resolve(cfg, index, nil, r, WrapImportSet([]string{"Shared"}), label.New("demo_repo", "app", "app"))
			if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			if len(l.errors) != tc.failures {
				t.Errorf("errors = %v, want %d", l.errors, tc.failures)
			}
		})
	}
}

func TestErrorsReturnsCopy(t *testing.T) {
	l := newDotLang()
	l.Fail(InPackage("x"), "one")
	got := l.Errors()
	got[0] = "changed"
	if l.Errors()[0] != "one" {
		t.Errorf("Errors aliases the driver state: %v", l.Errors())
	}
}

func TestResolveSpecForWantKind(t *testing.T) {
	spec := dotSpec()
	spec.ExtraKinds = []string{"dot_test"}
	l := NewSingleLang(spec)
	from := label.New("", "app", "app")
	for _, tc := range []struct{ kind, want string }{
		{dotKind, dotKind},
		{"dot_test", "dot_test"},
		{"filegroup", dotKind},
	} {
		got := l.ResolveSpecFor(config.New(), rule.NewRule(tc.kind, "app"), from)
		if got.WantKind != tc.want || got.Attr != "deps" {
			t.Errorf("%s: spec = {WantKind:%q Attr:%q}, want WantKind %q", tc.kind, got.WantKind, got.Attr, tc.want)
		}
	}
}

func findLang(t *testing.T, find func(ref ImportRef) JSLookup) (*SingleLang, *int) {
	t.Helper()
	calls := 0
	spec := dotSpec()
	spec.Lookups = func(pkg, name string) []string { calls++; return []string{name} }
	spec.Candidates = func(name string) []string { calls++; return nil }
	spec.Find = func(_ *config.Config, _ *resolve.RuleIndex, ref ImportRef) JSLookup { return find(ref) }
	return NewSingleLang(spec), &calls
}

func match(pkg, name string) resolve.FindResult {
	return resolve.FindResult{Label: label.New("", pkg, name)}
}

func TestResolveFindHook(t *testing.T) {
	from := label.New("", "app", "app")
	lookups := map[string]JSLookup{
		"Over":  {Override: label.New("", "o", "o"), HasOverride: true},
		"One":   {Matches: []resolve.FindResult{match("one", "one")}},
		"Self":  {Matches: []resolve.FindResult{match("app", "app")}},
		"Amb":   {Matches: []resolve.FindResult{match("a", "a"), match("b", "b")}},
		"Zero":  {},
		"Ig":    {},
		"dot.x": {Matches: []resolve.FindResult{match("never", "never")}},
	}
	l, calls := findLang(t, func(ref ImportRef) JSLookup { return lookups[ref.Root] })
	cfg := resolverConfig(t, nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Ig\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(dotKind, "app")
	refs := []ImportRef{{Root: "Over"}, {Root: "One"}, {Root: "Self"}, {Root: "Ig"}, {Root: "dot.x"}}
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapRefImportSet(refs), from)
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//o,//one" {
		t.Errorf("deps = %q, want //o,//one", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v, want none", l.errors)
	}
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(dotKind, "z"), WrapRefImportSet([]ImportRef{{Root: "Zero"}}), from)
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(dotKind, "a"), WrapRefImportSet([]ImportRef{{Root: "Amb"}}), from)
	if len(l.errors) != 2 || !strings.Contains(l.errors[0].Message, "unresolved import") || !strings.Contains(l.errors[1].Message, "ambiguous") {
		t.Errorf("errors = %v, want unresolved then ambiguous", l.errors)
	}
	if *calls != 0 {
		t.Errorf("Lookups/Candidates ran %d times with Find set", *calls)
	}
}

func TestResolveFindOverrideAndIgnoreConflict(t *testing.T) {
	l, _ := findLang(t, func(ImportRef) JSLookup {
		return JSLookup{Override: label.New("", "o", "o"), HasOverride: true}
	})
	cfg := resolverConfig(t, nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot Over\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	r := rule.NewRule(dotKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapRefImportSet([]ImportRef{{Root: "Over"}}), label.New("", "app", "app"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "both an exact resolve mapping and ignore") || r.Attr("deps") != nil {
		t.Errorf("errors = %v, deps = %v", l.errors, r.AttrStrings("deps"))
	}
}

func TestResolveUnownedRelativeAssetSkipped(t *testing.T) {
	l := newDotLang()
	cfg := resolverConfig(t, nil)
	file, err := rule.LoadData("BUILD.bazel", "app", []byte("# gazelle:dx_ignore_import dot app/a.css\n"))
	if err != nil {
		t.Fatal(err)
	}
	l.Configure(cfg, "app", file)
	l.generated.Add("app")
	r := rule.NewRule(dotKind, "app")
	asset := []ImportRef{{Root: "app/a.css", Relative: true, Ext: ".css"}, {Root: "app/b.css", Relative: true, Ext: ".css"}}
	l.Resolve(cfg, resolverIndex(l), nil, r, WrapRefImportSet(asset), label.New("", "app", "app"))
	if len(l.errors) != 0 || r.Attr("deps") != nil {
		t.Errorf("errors = %v, deps = %v, want a silent skip", l.errors, r.AttrStrings("deps"))
	}
	l.AfterResolvingDeps(context.Background())
	if len(l.errors) != 0 {
		t.Errorf("matching ignore read as stale: %v", l.errors)
	}
}

func TestResolveAttrFollowsResolveAttrs(t *testing.T) {
	cases := []struct {
		name  string
		attrs map[string]bool
		want  string
	}{
		{"none", nil, "deps"},
		{"data", map[string]bool{"data": true}, "data"},
		{"two", map[string]bool{"data": true, "deps": true}, "deps"},
	}
	for _, tc := range cases {
		spec := dotSpec()
		info := LibraryKindInfo()
		info.ResolveAttrs = tc.attrs
		spec.Kinds = map[string]rule.KindInfo{dotKind: info}
		l := NewSingleLang(spec)
		if got := l.ResolveSpecFor(config.New(), rule.NewRule(dotKind, "x"), label.New("", "p", "x")).Attr; got != tc.want {
			t.Errorf("%s: attr = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestJSImportRefs(t *testing.T) {
	got := JSImportRefs([]ImportRef{
		{Root: "zeta"},
		{Root: "fs"},
		{Root: "node:sqlite"},
		{Root: "sqlite"},
		{Root: "fs", Relative: true},
		{Root: "pkg"},
		{Root: "pkg", Relative: true, Ext: ".json"},
		{Root: "pkg"},
		{Root: "tried", Optional: true},
		{Root: "used", Optional: true},
		{Root: "used"},
	})
	want := []ImportRef{
		{Root: "fs", Relative: true},
		{Root: "pkg", Relative: true, Ext: ".json"},
		{Root: "pkg"},
		{Root: "sqlite"},
		{Root: "tried", Optional: true},
		{Root: "used"},
		{Root: "zeta"},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("refs = %+v, want %+v", got, want)
	}
	if empty := JSImportRefs(nil); len(empty) != 0 {
		t.Errorf("empty = %+v", empty)
	}
}

func TestSingleLangErrorPackages(t *testing.T) {
	Errors.Reset()
	t.Cleanup(Errors.Reset)
	l := newDotLang()
	bad := &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot"}}}
	l.Configure(config.New(), "", bad)
	l.Configure(config.New(), "a/b", bad)
	l.Configure(config.New(), "p", &rule.File{Directives: []rule.Directive{{Key: "dx_ignore_import", Value: "dot Stale"}}})
	l.generated.Add("p")
	l.Fail(InPackage("g/h"), "dot: generate failure")
	cfg := resolverConfig(t, nil)
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(dotKind, "y"), WrapImportSet([]string{"Unknown"}), label.New("", "x", "y"))
	l.AfterResolvingDeps(context.Background())
	var got []PackageRef
	for _, e := range Errors.Take() {
		got = append(got, e.Package)
	}
	want := []PackageRef{InPackage(""), InPackage("a/b"), InPackage("g/h"), InPackage("p"), InPackage("x")}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("error packages = %+v, want %+v", got, want)
	}
}

func TestApparentLoadsCoreAndExternalKinds(t *testing.T) {
	spec := dotSpec()
	spec.ExtraKinds = []string{"dot_binary", "dot_extra"}
	spec.KindDefs = map[string]string{"dot_extra": "@dot_rules//rules:defs.bzl"}
	names := map[string]string{"rules_dx": "dx", "dot_rules": "dotr"}
	got := NewSingleLang(spec).ApparentLoads(func(m string) string { return names[m] })
	want := []rule.LoadInfo{
		{Name: "@dx//dot:defs.bzl", Symbols: []string{"dot_library", "dot_binary"}},
		{Name: "@dotr//rules:defs.bzl", Symbols: []string{"dot_extra"}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
}

func TestApparentLoadsFallBackToModuleName(t *testing.T) {
	spec := dotSpec()
	spec.KindDefs = map[string]string{dotKind: "@dot_rules//rules:defs.bzl"}
	got := NewSingleLang(spec).ApparentLoads(func(string) string { return "" })
	if len(got) != 1 || got[0].Name != "@dot_rules//rules:defs.bzl" {
		t.Fatalf("got %v", got)
	}
}

func TestDropKeptRemovesGeneratedRuleOverKeptSrcs(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "", []byte("# keep\ndot_library(\n    name = \"lib\",\n    srcs = [\"a.dot\"],\n)\n"))
	if err != nil {
		t.Fatal(err)
	}
	covered := rule.NewRule(dotKind, "pkg")
	covered.SetAttr("srcs", []string{"a.dot"})
	other := rule.NewRule(dotKind, "other")
	other.SetAttr("srcs", []string{"a.dot", "b.dot"})
	got := dropKept(file, language.GenerateResult{
		Gen:     []*rule.Rule{covered, other},
		Imports: []any{"x", "y"},
	})
	if len(got.Gen) != 1 || got.Gen[0].Name() != "other" {
		t.Fatalf("Gen = %v, want only other", got.Gen)
	}
	if len(got.Imports) != 1 || got.Imports[0] != "y" {
		t.Fatalf("Imports = %v, want [y]", got.Imports)
	}
}

func TestGenerateSingleFileSweepsOnlyOwnedRules(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "kept.dot", "")
	dotFile(t, root, "other.dot", "")
	build := "dot_library(name = \"hand\", srcs = [\"kept.dot\"])\ndot_library(name = \"gone\", srcs = [\"deleted.dot\"])\n"
	file, err := rule.LoadData(filepath.Join(root, "BUILD.bazel"), "", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	args := language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, File: file, RegularFiles: []string{"other.dot"}}
	result := GenerateSingleFile(args, map[string]rule.KindInfo{dotKind: LibraryKindInfo()}, SingleFileSpec{
		LanguageName: dotLanguage, LibraryKind: dotKind, IsSource: isDot2,
		TargetName:   func(name string) (string, error) { return strings.TrimSuffix(name, ".dot"), nil },
		ParseImports: func([]byte, string) []ImportRef { return nil },
		Wrap:         WrapRefImportSet,
	}, newDotLang())
	var empty []string
	for _, r := range result.Empty {
		empty = append(empty, r.Name())
	}
	if !slices.Equal(empty, []string{"gone"}) {
		t.Errorf("Empty = %v, want [gone]", empty)
	}
}

func TestAncestorOwnerReadsEveryAttribute(t *testing.T) {
	cfg, root := externalConfig(t)
	cfg.ValidBuildFileNames = []string{"BUILD.bazel"}
	dotFile(t, root, "suite/BUILD.bazel", `suite(
    name = "conformance",
    srcs = glob(["src/**/*.rb", "**/*.txt"]),
    quality = {"lint_source": "lib/dirty.rb"},
    sysroot = "/opt/sysroot",
    deps = ["//suite:labelled/x.rb", "//tools/lint", "@other//docs/api"],
)

exports_files(["bin/tool.rb"])
`)
	dotFile(t, root, "suite/src/deep/a.rb", "")
	dotFile(t, root, "suite/src/text/a.txt", "")
	for _, cached := range []bool{false, true} {
		if cached {
			CacheDirs(cfg)
		}
		for rel, want := range map[string]string{
			"suite/lib": "//suite:conformance", "suite/labelled": "//suite:conformance", "suite/src": "//suite:conformance", "suite/src/deep": "//suite:conformance",
			"suite/bin": "//suite:bin/tool.rb", "suite/src/text": "", "suite/tools": "", "suite/docs": "", "suite/other": "",
		} {
			if owner, ok := AncestorOwner(cfg, rel); ok != (want != "") || owner != want {
				t.Errorf("cached=%v: AncestorOwner(%s) = %q, %v; want %q", cached, rel, owner, ok, want)
			}
		}
	}
	dotFile(t, root, "suite/BUILD.bazel", "")
	if owner, ok := AncestorOwner(cfg, "suite/lib"); !ok || owner != "//suite:conformance" {
		t.Errorf("AncestorOwner(suite/lib) read suite/BUILD.bazel again: %q, %v", owner, ok)
	}
}

func TestAncestorOwnerOfASourceDir(t *testing.T) {
	cfg, root := externalConfig(t)
	cfg.ValidBuildFileNames = []string{"BUILD.bazel"}
	dotFile(t, root, "pkg/BUILD.bazel", `
tree(name = "tree", source_dir = "src")
tree(name = "here", source_dir = ".")
tree(name = "above", source_dir = "../beside")
library(name = "library", strip_prefix = "plain")
`)
	for _, file := range []string{"pkg/src/a.dot", "pkg/src/deep/er/a.dot", "pkg/src/own/BUILD.bazel", "pkg/src/own/below/a.dot", "pkg/plain/a.dot", "beside/a.dot"} {
		dotFile(t, root, file, "")
	}
	for rel, want := range map[string]string{
		"pkg/src": "//pkg:tree", "pkg/src/deep": "//pkg:tree", "pkg/src/deep/er": "//pkg:tree",
		"pkg/src/own": "", "pkg/src/own/below": "", "pkg/plain": "", "beside": "",
	} {
		if owner, ok := AncestorOwner(cfg, rel); ok != (want != "") || owner != want {
			t.Errorf("AncestorOwner(%s) = %q, %v; want %q", rel, owner, ok, want)
		}
	}
}

func TestGenerateSkipsAncestorOwnedPackages(t *testing.T) {
	cfg, root := externalConfig(t)
	cfg.ValidBuildFileNames = []string{"BUILD.bazel"}
	dotFile(t, root, "suite/BUILD.bazel", `suite(name = "conformance", data = glob(["testdata/**"]))`)
	dotFile(t, root, "suite/testdata/broken/a.dot", "")
	dotFile(t, root, "suite/testdata/empty/a.txt", "")
	spec := dotSpec()
	spec.Generate = func(args language.GenerateArgs, _ map[string]rule.KindInfo, rep Reporter) language.GenerateResult {
		if slices.Contains(args.RegularFiles, "a.dot") {
			rep.Fail(InPackage(args.Rel), "broken source")
		}
		return language.GenerateResult{}
	}
	l := NewSingleLang(spec)
	TakeAncestorOwned()
	for dir, file := range map[string]string{"broken": "a.dot", "empty": "a.txt"} {
		l.GenerateRules(language.GenerateArgs{Config: cfg, Rel: "suite/testdata/" + dir, RegularFiles: []string{file}})
	}
	if l.Failed() {
		t.Errorf("errors = %v, want none for sources an ancestor owns", l.Errors())
	}
	want := []AncestorOwnedNotice{{Package: "suite/testdata/broken", Rule: "//suite:conformance"}}
	if got := TakeAncestorOwned(); !slices.Equal(got, want) {
		t.Errorf("notices = %v, want %v", got, want)
	}
}
