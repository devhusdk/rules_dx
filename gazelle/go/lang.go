package golang

import (
	"cmp"
	"errors"
	"fmt"
	"io/fs"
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
	"github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"golang.org/x/mod/modfile"
)

var goManifestFile = common.ManifestName("go")

const languageName = "go"

const (
	runfilesImport = "github.com/bazelbuild/rules_go/go/runfiles"
	rulesGoModule  = "rules_go"
)

var bazelModuleImports = map[string]string{
	"github.com/bazelbuild/rules_go":         rulesGoModule,
	"github.com/bazelbuild/bazel-gazelle":    "gazelle",
	"github.com/bazel-contrib/bazel-gazelle": "gazelle",
}

func fromBazelModule(c *config.Config, imp string, found []label.Label) []label.Label {
	if len(found) == 0 || c.ModuleToApparentName == nil {
		return found
	}
	for prefix, module := range bazelModuleImports {
		pkg, under := strings.CutPrefix(imp, prefix+"/")
		if repo := c.ModuleToApparentName(module); under && repo != "" {
			return []label.Label{label.New(repo, pkg, path.Base(pkg))}
		}
	}
	return found
}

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
		Derives:        func(c *config.Config, dep label.Label) bool { return common.ImportedRepo(c, dep.Repo) },
		UnresolvedHint: "add a go_library with that importpath, require its module directly in " + goManifestFile + ", or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (l *goLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	importpath := r.AttrString("importpath")
	if importpath == "" {
		return nil
	}
	return l.Indexed(r, f, []resolve.ImportSpec{{Lang: languageName, Imp: importpath}})
}

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	var sources []string
	var testSources []string
	files := make(map[string]File)
	tests := make(map[string]Tests)
	joins := make(map[string][]string)
	rep.Adopt(adoption(args, files, joins, rep))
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
			found, testsErr := ParseTests(content)
			tests[name] = Tests{
				Any:        found.Any || testsErr != nil,
				Benchmarks: found.Benchmarks || testsErr != nil && hasKind(args.File, BenchmarkKind),
			}
			continue
		}
		sources = append(sources, name)
	}
	sort.Strings(sources)
	sort.Strings(testSources)
	native := nativeSources(args.RegularFiles)
	if rep.Failed() {
		return language.GenerateResult{}
	}
	if len(sources) == 0 && len(testSources) == 0 {
		return mergeStale(args, language.GenerateResult{}, rep)
	}
	owners := common.FileOwners(args, goKinds)
	if refusals := refuse(files, sources, testSources); len(refusals) > 0 {
		if held(owners, sources, LibraryKind, BinaryKind) && held(owners, testSources, TestKind, BenchmarkKind) {
			return common.MergeStaleOwned(args, language.GenerateResult{}, goKinds, withoutSources(args, rep))
		}
		for _, refusal := range refusals {
			rep.Fail(common.InPackage(args.Rel), "go: %s: %s", args.Rel, refusal)
		}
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

	allImports := newImports(sources)
	testOnly := len(sources) == 0

	isMain := !testOnly && files[sources[0]].Package == "main"
	kind := LibraryKind
	var ruleSrcs []string
	var plansRule bool
	var library string
	var libraryErr error
	if isMain {
		kind = BinaryKind
		ruleSrcs, plansRule = binarySources(owners, sources, name)
	} else if !testOnly {
		if library, libraryErr = owners.Choose(sources, LibraryKind, name); libraryErr != nil {
			if len(owners.Left(sources, LibraryKind, name)) > 0 {
				rep.Fail(common.InPackage(args.Rel), "go: %s: %v", args.Rel, libraryErr)
				return language.GenerateResult{}
			}
		} else if library == "" || library == name {
			ruleSrcs = owners.Left(sources, LibraryKind, name)
			plansRule = len(ruleSrcs) > 0
		} else {
			joins[library] = slices.DeleteFunc(owners.Left(sources, LibraryKind, library), func(src string) bool {
				names, _ := owners.Names(src, LibraryKind)
				return slices.Contains(names, library)
			})
		}
		if plansRule {
			library = name
		}
	}
	clear(seen)
	imports := newImports(ruleSrcs)
	testSrcs := owners.Left(testSources, TestKind, testName)
	benchSrcs := owners.Left(testSources, BenchmarkKind, benchName)
	hasTest := slices.ContainsFunc(testSrcs, func(src string) bool { return tests[src].Any })
	hasBench := slices.ContainsFunc(benchSrcs, func(src string) bool { return tests[src].Benchmarks })
	inLibrary := maps.Clone(seen)
	if !isMain && !plansRule {
		for _, src := range sources {
			if names, _ := owners.Names(src, LibraryKind); library != "" && (slices.Contains(names, library) || slices.Contains(joins[library], src)) {
				for _, imported := range files[src].Imports {
					inLibrary[imported] = true
				}
			}
		}
	}
	importsOfTests := func(srcs []string) []string {
		clear(seen)
		if isMain {
			return mergeSorted(allImports, slices.DeleteFunc(newImports(srcs), func(imported string) bool { return slices.Contains(allImports, imported) }))
		}
		maps.Copy(seen, inLibrary)
		return newImports(srcs)
	}
	embedLibrary := func(r *rule.Rule) bool {
		old := common.ExistingRule(args.File, r.Kind(), r.Name())
		switch {
		case isMain:
		case library != "":
			r.SetAttr("embed", []string{":" + library})
		case testOnly && (old == nil || slices.Equal(old.AttrStrings("embed"), []string{":" + name})):
		case old == nil:
			if libraryErr != nil {
				rep.Fail(common.InPackage(args.Rel), "go: %s: %v", args.Rel, libraryErr)
			}
			return false
		case old.Attr("embed") != nil:
			r.SetAttr("embed", old.Attr("embed"))
		}
		return true
	}
	testRule, benchRule := rule.NewRule(TestKind, testName), rule.NewRule(BenchmarkKind, benchName)
	hasTest, hasBench = hasTest && embedLibrary(testRule), hasBench && embedLibrary(benchRule)
	if rep.Failed() {
		return language.GenerateResult{}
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

	data, dataErr := hasTestdata(args.Dir)
	if dataErr != nil {
		rep.Fail(common.InPackage(args.Rel), "go: %s: list testdata: %v", args.Rel, dataErr)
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
		add(r, slices.Concat(ruleSrcs, owners.Left(native, kind, name)), imports)
		if !isMain && r.Attr("importpath") == nil && args.File != nil {
			if old, matchErr := merger.Match(args.File.Rules, r, goKinds[kind], args.Config.AliasMap); matchErr == nil && old != nil && old.Attr("importpath") != nil {
				r.SetAttr("importpath", old.Attr("importpath"))
			}
		}
		if !isMain && r.Attr("importpath") == nil {
			if !rep.Failed() {
				rep.Fail(common.InPackage(args.Rel), "go: %s: no %s with a module line at or above this directory; run `go mod init <module>` or write importpath by hand", cmp.Or(args.Rel, "."), goManifestFile)
			}
			return language.GenerateResult{}
		}
	}
	addTests := func(r *rule.Rule, srcs []string) {
		testImports := importsOfTests(srcs)
		if isMain {
			srcs = slices.Concat(sources, owners.Left(native, BinaryKind, name), srcs)
		}
		var generated build.Expr
		if data {
			generated = rule.ExprFromValue(common.GoTestData())
		}
		common.SetOwnedAttr(r, common.ExistingRule(args.File, r.Kind(), r.Name()), "data", generated, common.IsGoTestData)
		add(r, srcs, testImports)
	}
	if hasTest {
		addTests(testRule, testSrcs)
	}
	if hasBench {
		addTests(benchRule, benchSrcs)
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return mergeStale(args, result, rep)
}

func hasTestdata(dir string) (bool, error) {
	root := filepath.Join(dir, common.GoTestDataDir)
	found := false
	err := filepath.WalkDir(root, func(name string, entry fs.DirEntry, err error) error {
		switch {
		case errors.Is(err, fs.ErrNotExist) && name == root:
			return fs.SkipAll
		case err != nil:
			return err
		case !entry.IsDir():
			found = true
			return fs.SkipAll
		}
		for _, build := range []string{"BUILD.bazel", "BUILD"} {
			info, statErr := os.Stat(filepath.Join(name, build))
			switch {
			case statErr == nil && !info.IsDir():
				return fs.SkipDir
			case statErr != nil && !errors.Is(statErr, fs.ErrNotExist):
				return statErr
			}
		}
		return nil
	})
	return found, err
}

func refuse(files map[string]File, sources, testSources []string) []string {
	cgo := func(srcs []string) (refusals []string) {
		for _, src := range srcs {
			if slices.ContainsFunc(files[src].Imports, IsCgoImport) {
				refusals = append(refusals, fmt.Sprintf("%s imports cgo (\"C\"); cgo stays handwritten, so split cgo sources into their own handwritten directory before adopting generation", src))
			}
		}
		return refusals
	}
	if refusals := cgo(sources); len(refusals) > 0 {
		return refusals
	}
	packages := make(map[string]bool)
	for _, src := range sources {
		packages[files[src].Package] = true
	}
	if len(sources) == 0 {
		for _, src := range testSources {
			packages[strings.TrimSuffix(files[src].Package, "_test")] = true
		}
	}
	if len(packages) > 1 {
		if packages["main"] {
			return []string{"package main is mixed with another package in one directory; split the package-main sources into their own directory before adopting generation"}
		}
		return []string{fmt.Sprintf("mixed packages %s in one directory; split the directory before adopting generation", strings.Join(slices.Sorted(maps.Keys(packages)), ", "))}
	}
	var refusals []string
	libPkg := slices.Collect(maps.Keys(packages))[0]
	for _, src := range testSources {
		if pkg := files[src].Package; pkg != libPkg && pkg != libPkg+"_test" {
			refusals = append(refusals, fmt.Sprintf("%s declares package %s, want %s or %s_test; split the directory before adopting generation", src, pkg, libPkg, libPkg))
		}
	}
	return append(refusals, cgo(testSources)...)
}

func held(owners *common.Owners, files []string, kinds ...string) bool {
	return common.AllMatch(files, func(file string) bool {
		return slices.ContainsFunc(kinds, func(kind string) bool {
			names, unnamed := owners.Names(file, kind)
			return unnamed || len(names) > 0
		})
	})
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

func withoutSources(args language.GenerateArgs, rep common.Reporter) func(*rule.Rule) bool {
	lost := common.LostPackageBinary(args, goKinds, BinaryKind, func(file string) bool { return common.HasExt(file, SupportedExts) }, func() (string, error) {
		return common.PackageTargetName(args, goRootHint(args, rep))
	})
	sourcesGone := common.OwnsByName(args, "")
	return func(r *rule.Rule) bool {
		if r.Kind() == BinaryKind {
			return lost(r)
		}
		return sourcesGone(r)
	}
}

func staleRules(args language.GenerateArgs, rep common.Reporter) func(*rule.Rule) bool {
	gone := withoutSources(args, rep)
	owners := common.FileOwners(args, goKinds)
	name, err := common.PackageTargetName(args, goRootHint(args, rep))
	conventional := map[string]string{LibraryKind: name, TestKind: name + "_test", BenchmarkKind: name + "_bench"}
	return func(r *rule.Rule) bool {
		return gone(r) || err == nil && r.Name() == conventional[r.Kind()] && !owners.Embedded(r.Name(), BinaryKind)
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
	defer common.KeepDeps(c, from, r)
	spec := l.ResolveSpecFor(c, r, from)
	spec.NearestLocked = func(name string) []label.Label {
		labels, err := common.NearestGoModule(c, from.Pkg, name)
		if err != nil {
			l.Fail(common.InPackage(from.Pkg), "go: %s: %v", from, err)
		}
		return fromBazelModule(c, name, common.NameGoDeps(c, name, labels))
	}
	locked := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		found, hint := locked(name)
		return common.WrittenGoPackage(c, r, spec.Attr, from, name, fromBazelModule(c, name, common.NameGoDeps(c, name, found))), hint
	}
	spec.SkipDep = func(dep label.Label) bool { return embeds(r, from, dep) }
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
	spec.FailUnresolved = func(from label.Label, name, module, hint string) {
		if leaf := path.Base(name); leaf != name {
			if override, found := resolve.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: leaf}, languageName); found {
				l.Fail(common.InPackage(from.Pkg), "go: %s: unresolved import %q; # gazelle:resolve go %s %s names only the last path element, so key it by the full import path", from, name, leaf, override)
				return
			}
		}
		unresolved(from, name, module, hint)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func init() { common.RegisterLanguage(NewLanguage) }
