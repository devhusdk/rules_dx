package golang

import (
	"os"
	"path"
	"path/filepath"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"golang.org/x/mod/modfile"
)

var goManifestFile = common.ManifestName("go")

const languageName = "go"

var testKindInfo = rule.KindInfo{
	MatchAttrs:    []string{"srcs"},
	NonEmptyAttrs: map[string]bool{"srcs": true},
	MergeableAttrs: map[string]bool{
		"srcs":  true,
		"deps":  true,
		"embed": true,
	},
	ResolveAttrs: map[string]bool{"deps": true},
}

var goKinds = map[string]rule.KindInfo{
	LibraryKind: rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs":       true,
			"deps":       true,
			"importpath": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
	BinaryKind: rule.KindInfo{
		MatchAttrs:     []string{"srcs"},
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"srcs": true, "deps": true},
		ResolveAttrs:   map[string]bool{"deps": true},
	},
	TestKind:      testKindInfo,
	BenchmarkKind: testKindInfo,
}

type goLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language { return newLang() }

func newLang() *goLang {
	return &goLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{BinaryKind, TestKind, BenchmarkKind},
		Kinds:          goKinds,
		DefsPackage:    "go:defs.bzl",
		IsStdLib:       IsStdLib,
		External:       "go",
		UnresolvedHint: "add a go_library with that importpath, require its module directly in " + goManifestFile + ", or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (*goLang) Imports(_ *config.Config, r *rule.Rule, _ *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	importpath := r.AttrString("importpath")
	if importpath == "" {
		return nil
	}
	return []resolve.ImportSpec{{Lang: languageName, Imp: importpath}}
}

func isSupported(name string) bool {
	for _, ext := range SupportedExts {
		if strings.HasSuffix(name, ext) {
			return true
		}
	}
	return false
}

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	var sources []string
	var testSources []string
	var benchSources []string
	files := make(map[string]File)
	for _, name := range args.RegularFiles {
		if !isSupported(name) {
			continue
		}
		content, err := os.ReadFile(filepath.Join(args.Dir, name))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "go: %s: read %s: %v", args.Rel, name, err)
			continue
		}
		file, err := ParseFile(content)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "go: %s: parse %s: %v", args.Rel, name, err)
			continue
		}
		if file.Excluded {
			continue
		}
		files[name] = file
		if IsTestSource(name) {
			testSources = append(testSources, name)
			if HasBenchmarks(content) {
				benchSources = append(benchSources, name)
			}
			continue
		}
		sources = append(sources, name)
	}
	sort.Strings(sources)
	sort.Strings(testSources)
	if rep.Failed() {
		return language.GenerateResult{}
	}
	if len(sources) == 0 && len(testSources) == 0 {
		return mergeStale(args.File, language.GenerateResult{})
	}
	if len(sources) == 0 {
		rep.Fail(common.InPackage(args.Rel), "go: %s: test sources %s without non-test sources; add the package sources to this directory or split the tests before adopting generation", args.Rel, strings.Join(testSources, ", "))
		return language.GenerateResult{}
	}

	name, err := common.PackageTargetName(args, goRootHint(args))
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "go: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	testName := name + "_test"
	benchName := name + "_bench"

	seen := make(map[string]bool)
	newImports := func(srcs []string) []string {
		var out []string
		for _, src := range srcs {
			for _, root := range files[src].Imports {
				if IsCgoImport(root) {
					rep.Fail(common.InPackage(args.Rel), "go: %s: %s imports cgo (\"C\"); cgo stays handwritten, so split cgo sources into their own handwritten directory before adopting generation", args.Rel, src)
					continue
				}
				if IsStdLib(root) || seen[root] {
					continue
				}
				seen[root] = true
				out = append(out, root)
			}
		}
		sort.Strings(out)
		return out
	}

	packages := make(map[string]bool)
	for _, src := range sources {
		packages[files[src].Package] = true
	}
	imports := newImports(sources)
	if rep.Failed() {
		return language.GenerateResult{}
	}
	if packages["main"] && len(packages) > 1 {
		rep.Fail(common.InPackage(args.Rel), "go: %s: package main is mixed with another package in one directory; split the package-main sources into their own directory before adopting generation", args.Rel)
		return language.GenerateResult{}
	}
	if len(packages) > 1 {
		names := make([]string, 0, len(packages))
		for pkg := range packages {
			names = append(names, pkg)
		}
		sort.Strings(names)
		rep.Fail(common.InPackage(args.Rel), "go: %s: mixed packages %s in one directory; split the directory before adopting generation", args.Rel, strings.Join(names, ", "))
		return language.GenerateResult{}
	}
	libPkg := files[sources[0]].Package

	for _, src := range testSources {
		if pkg := files[src].Package; pkg != libPkg && pkg != libPkg+"_test" {
			rep.Fail(common.InPackage(args.Rel), "go: %s: %s declares package %s, want %s or %s_test; split the directory before adopting generation", args.Rel, src, pkg, libPkg, libPkg)
		}
	}
	testImports := newImports(testSources)
	if rep.Failed() {
		return language.GenerateResult{}
	}

	isMain := libPkg == "main"
	kind := LibraryKind
	testSrcs := testSources
	if isMain {
		kind = BinaryKind
		testSrcs = append(append([]string{}, sources...), testSources...)
		testImports = mergeSorted(imports, testImports)
	}
	handwrittenBinary := isMain && hasKind(args.File, BinaryKind)

	claimants := []Claimant{{Name: name, Source: args.Rel, Kind: kind}}
	if handwrittenBinary {
		claimants = nil
	}
	if len(testSources) > 0 {
		claimants = append(claimants, Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	if len(benchSources) > 0 {
		claimants = append(claimants, Claimant{Name: benchName, Source: args.Rel, Kind: BenchmarkKind})
	}
	if err := checkClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "go: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}

	result := language.GenerateResult{}
	if !handwrittenBinary {
		r := rule.NewRule(kind, name)
		r.SetAttr("srcs", sources)
		if importpath, ok := goImportPath(args.Config.RepoRoot, args.Dir); ok && !isMain {
			r.SetAttr("importpath", importpath)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	if len(testSources) > 0 {
		t := rule.NewRule(TestKind, testName)
		common.SizeSmall(t)
		t.SetAttr("srcs", testSrcs)
		if !isMain {
			t.SetAttr("embed", []string{":" + name})
		}
		result.Gen = append(result.Gen, t)
		result.Imports = append(result.Imports, common.WrapImportSet(testImports))
	}
	if len(benchSources) > 0 {
		b := rule.NewRule(BenchmarkKind, benchName)
		b.SetAttr("srcs", testSrcs)
		if !isMain {
			b.SetAttr("embed", []string{":" + name})
		}
		result.Gen = append(result.Gen, b)
		result.Imports = append(result.Imports, common.WrapImportSet(testImports))
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return mergeStale(args.File, result)
}

func checkClaims(file *rule.File, other []*rule.Rule, claimants []Claimant) error {
	return common.CheckClaims(file, other, claimants)
}

func mergeStale(file *rule.File, result language.GenerateResult) language.GenerateResult {
	return common.MergeStaleOwned(file, result, goKinds, func(r *rule.Rule) bool { return r.Kind() != BinaryKind })
}

func hasKind(file *rule.File, kind string) bool {
	if file == nil {
		return false
	}
	for _, r := range file.Rules {
		if r.Kind() == kind {
			return true
		}
	}
	return false
}

func mergeSorted(a, b []string) []string {
	out := append(append([]string{}, a...), b...)
	sort.Strings(out)
	return out
}

func goImportPath(repoRoot, dir string) (string, bool) {
	cleanDir := filepath.Clean(dir)
	cleanRoot := filepath.Clean(repoRoot)
	for cur := cleanDir; ; cur = filepath.Dir(cur) {
		candidate := filepath.Join(cur, goManifestFile)
		if content, err := os.ReadFile(candidate); err == nil {
			module := modfile.ModulePath(content)
			if module == "" {
				return "", false
			}
			rel, err := filepath.Rel(cur, cleanDir)
			if err != nil {
				return "", false
			}
			slash := filepath.ToSlash(rel)
			if slash == "." || slash == "" {
				return module, true
			}
			return module + "/" + slash, true
		}
		if cur == cleanRoot || cur == filepath.Dir(cur) {
			return "", false
		}
		if len(cur) < len(cleanRoot) || !strings.HasPrefix(cur, cleanRoot) {
			return "", false
		}
	}
}

func embeds(r *rule.Rule, from, dep label.Label) bool {
	for _, e := range r.AttrStrings("embed") {
		lbl, err := label.Parse(e)
		if err != nil {
			continue
		}
		if lbl.Relative {
			lbl = label.New(from.Repo, from.Pkg, lbl.Name)
		}
		if lbl.Repo == "" {
			lbl.Repo = from.Repo
		}
		if lbl == dep {
			return true
		}
	}
	return false
}

func (l *goLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw interface{}, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	if r.Kind() == TestKind || r.Kind() == BenchmarkKind {
		spec.SkipDep = func(dep label.Label) bool { return embeds(r, from, dep) }
	}
	unresolved := spec.FailUnresolved
	spec.FailUnresolved = func(from label.Label, name string, hint string) {
		if leaf := path.Base(name); leaf != name {
			if override, found := resolve.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: leaf}, languageName); found {
				l.Fail(common.InPackage(from.Pkg), "go: %s: unresolved import %q; # gazelle:resolve go %s %s names only the last path element, so key it by the full import path", from, name, leaf, override)
				return
			}
		}
		unresolved(from, name, hint)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func init() { common.RegisterLanguage(NewLanguage) }
