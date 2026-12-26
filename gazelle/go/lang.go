package golang

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"golang.org/x/mod/modfile"
)

var goManifestFile = common.ManifestName("go")

const languageName = "go"

const (
	runfilesImport = "github.com/bazelbuild/rules_go/go/runfiles"
	rulesGoModule  = "rules_go"
)

var goKinds = map[string]rule.KindInfo{
	LibraryKind:   common.LibraryKindInfo("importpath", "embedsrcs"),
	BinaryKind:    common.LibraryKindInfo("embedsrcs"),
	TestKind:      common.LibraryKindInfo("embed", "embedsrcs"),
	BenchmarkKind: common.LibraryKindInfo("embed", "embedsrcs"),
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
		Places:         func(name string) bool { return common.HasExt(name, SupportedExts) && !ignoredByGo(name) },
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

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	var sources []string
	var testSources []string
	hasTest := false
	hasBench := false
	files := make(map[string]File)
	for _, name := range args.RegularFiles {
		if !common.HasExt(name, SupportedExts) || ignoredByGo(name) {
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
			tests, testsErr := ParseTests(content)
			hasTest = hasTest || tests.Any || testsErr != nil
			hasBench = hasBench || tests.Benchmarks || testsErr != nil && hasKind(args.File, BenchmarkKind)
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
		return mergeStale(args, language.GenerateResult{}, rep)
	}
	if len(sources) == 0 {
		rep.Fail(common.InPackage(args.Rel), "go: %s: test sources %s without non-test sources; add the package sources to this directory or split the tests before adopting generation", args.Rel, strings.Join(testSources, ", "))
		return language.GenerateResult{}
	}

	name, err := common.PackageTargetName(args, goRootHint(args, rep))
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
		names := slices.Sorted(maps.Keys(packages))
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
	plansRule, ruleSrcs := true, sources
	if isMain {
		ruleSrcs, plansRule = binarySources(common.FileOwners(args, goKinds), sources, name)
		clear(seen)
		imports = newImports(ruleSrcs)
	}
	var claimants []Claimant
	if plansRule {
		claimant := Claimant{Name: name, Source: args.Rel, Kind: kind}
		if isMain {
			claimant.Source = path.Join(args.Rel, slices.Concat(ruleSrcs, sources)[0])
			claimant.Sole = !hasTest && !hasBench
			claimant.Yield = func() { plansRule = false }
		}
		claimants = append(claimants, claimant)
	}
	if hasTest {
		claimants = append(claimants, Claimant{Name: testName, Source: args.Rel, Kind: TestKind})
	}
	if hasBench {
		claimants = append(claimants, Claimant{Name: benchName, Source: args.Rel, Kind: BenchmarkKind})
	}
	left := common.WithoutStale(args, goKinds, staleRules(args, rep))
	if checkErr := checkClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claimants)); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "go: %s: %v", args.Rel, checkErr)
		return language.GenerateResult{}
	}

	result := language.GenerateResult{}
	add := func(r *rule.Rule, srcs, imports []string) {
		r.SetAttr("srcs", srcs)
		if setErr := setEmbedSources(args, r, files, srcs); setErr != nil {
			rep.Fail(common.InPackage(args.Rel), "go: %s: list //go:embed files: %v", args.Rel, setErr)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(imports))
	}
	if plansRule {
		r := rule.NewRule(kind, name)
		if !isMain {
			if importpath, ok := goImportPath(args.Config, args.Rel, rep); ok {
				r.SetAttr("importpath", importpath)
			}
		}
		add(r, ruleSrcs, imports)
		if !isMain && r.Attr("importpath") == nil && args.File != nil {
			if old, matchErr := merger.Match(args.File.Rules, r, goKinds[kind], args.Config.AliasMap); matchErr == nil && old != nil && old.Attr("importpath") != nil {
				r.SetAttr("importpath", old.Attr("importpath"))
			}
		}
	}
	if hasTest {
		t := rule.NewRule(TestKind, testName)
		if !isMain {
			t.SetAttr("embed", []string{":" + name})
		}
		add(t, testSrcs, testImports)
	}
	if hasBench {
		b := rule.NewRule(BenchmarkKind, benchName)
		if !isMain {
			b.SetAttr("embed", []string{":" + name})
		}
		add(b, testSrcs, testImports)
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return mergeStale(args, result, rep)
}

func binarySources(owners *common.Owners, sources []string, conventional string) (srcs []string, plans bool) {
	left := owners.Left(sources, BinaryKind, conventional)
	holds := slices.ContainsFunc(left, func(src string) bool {
		names, _ := owners.Names(src, BinaryKind)
		return len(names) > 0
	})
	joins := len(left) > 0 && slices.ContainsFunc(sources, func(src string) bool {
		return slices.ContainsFunc(owners.Embedding(src, BinaryKind), func(owner common.Owner) bool { return owner.Name == conventional })
	})
	return left, holds || joins || len(left) == len(sources)
}

func checkClaims(file *rule.File, other []*rule.Rule, claimants []Claimant) error {
	return common.CheckClaims(file, other, claimants)
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, rep common.Reporter) language.GenerateResult {
	return common.MergeStaleOwned(args, result, goKinds, staleRules(args, rep))
}

func staleRules(args language.GenerateArgs, rep common.Reporter) func(*rule.Rule) bool {
	lost := common.LostPackageBinary(args, goKinds, BinaryKind, func(file string) bool { return common.HasExt(file, SupportedExts) }, func() (string, error) {
		return common.PackageTargetName(args, goRootHint(args, rep))
	})
	owners := common.FileOwners(args, goKinds)
	return func(r *rule.Rule) bool {
		if r.Kind() == BinaryKind {
			return lost(r)
		}
		return !owners.Embedded(r.Name(), BinaryKind) || r.Attr("srcs") != nil && !common.HasSourceOnDisk(args, r)
	}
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

func goImportPath(c *config.Config, rel string, rep common.Reporter) (string, bool) {
	dir, ok := common.NearestDir(c, rel, goManifestFile)
	if !ok {
		return "", false
	}
	type goModule struct {
		path string
		err  error
	}
	module := common.Cached(c, "go.mod", dir, func() goModule {
		content, err := common.ReadOptional(filepath.Join(c.RepoRoot, filepath.FromSlash(dir), goManifestFile))
		return goModule{modfile.ModulePath(content), err}
	})
	if module.err != nil {
		common.FailRead(rep.Fail, languageName, dir, goManifestFile, module.err)
	}
	if module.path == "" {
		return "", false
	}
	return path.Join(module.path, strings.TrimPrefix(rel, dir)), true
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

func rulesGoRepo(c *config.Config) string {
	if c.ModuleToApparentName == nil {
		return ""
	}
	return c.ModuleToApparentName(rulesGoModule)
}

func (l *goLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	if r.Kind() == TestKind || r.Kind() == BenchmarkKind {
		spec.SkipDep = func(dep label.Label) bool { return embeds(r, from, dep) }
	}
	if repo := rulesGoRepo(c); repo != "" {
		spec.WellKnown = map[string]string{runfilesImport: "@" + repo + "//go/runfiles"}
	} else {
		missing := spec.MissingExternalHint
		spec.MissingExternalHint = func(pkg, name string) string {
			if name != runfilesImport {
				return missing(pkg, name)
			}
			return "add bazel_dep(name = \"" + rulesGoModule + "\") to MODULE.bazel"
		}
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
