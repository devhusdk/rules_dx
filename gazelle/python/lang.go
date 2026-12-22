package python

import (
	"fmt"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	languageName = "python"
	libraryKind  = "python_library"
	testKind     = "python_test"
	binaryKind   = "python_binary"

	runfilesImport = "python.runfiles"
)

var pythonKinds = map[string]rule.KindInfo{
	libraryKind: common.LibraryKindInfo("imports", "aspect_hints"),
	testKind:    common.LibraryKindInfo("imports", "aspect_hints"),
	binaryKind:  binaryKindInfo(),
	ruffKind:    ruffKindInfo(),
}

func ruffKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"tool"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true, "data": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"main"},
		NonEmptyAttrs: map[string]bool{"deps": true},
		MergeableAttrs: map[string]bool{
			"imports":      true,
			"deps":         true,
			"aspect_hints": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

type pythonLang struct{ *common.SingleLang }

func NewLanguage() language.Language { return newLang() }

func newLang() *pythonLang {
	return &pythonLang{common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    libraryKind,
		ExtraKinds:     []string{testKind, binaryKind, ruffKind},
		KindDefs:       map[string]string{ruffKind: nativeDefs},
		ConfigureExt:   configureRuff,
		Kinds:          pythonKinds,
		DefsPackage:    "python:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(name string) bool { return strings.HasSuffix(name, ".py") },
		IsStdLib:       IsStdLib,
		Find:           findModule,
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		External:       "python",
		Generate:       generateRules,
	})}
}

func (l *pythonLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != libraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	root := ""
	if imports := r.AttrStrings("imports"); len(imports) > 0 {
		root = path.Join(pkg, imports[0])
		if root == "." {
			root = ""
		}
	}
	var specs []resolve.ImportSpec
	for _, src := range r.AttrStrings("srcs") {
		if !strings.HasSuffix(src, ".py") || IsTestFile(src) || IsConftest(src) {
			continue
		}
		p := path.Join(pkg, src)
		if root != "" {
			var ok bool
			if p, ok = strings.CutPrefix(p, root+"/"); !ok {
				continue
			}
		}
		module := strings.ReplaceAll(strings.TrimSuffix(p, ".py"), "/", ".")
		if module == "__init__" {
			continue
		}
		module = strings.TrimSuffix(module, ".__init__")
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: module})
	}
	return specs
}

func findModule(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
	name := ref.Spec
	if name == "" {
		name = ref.Root
	}
	for {
		imp := resolve.ImportSpec{Lang: languageName, Imp: name}
		if override, ok := resolve.FindRuleWithOverride(c, imp, languageName); ok {
			return common.JSLookup{Override: override, HasOverride: true, Matched: name}
		}
		if matches := ix.FindRulesByImportWithConfig(c, imp, languageName); len(matches) > 0 {
			return common.JSLookup{Matches: matches, Matched: name}
		}
		if name == runfilesImport {
			return common.JSLookup{Override: label.Label{Repo: "rules_python", Pkg: "python/runfiles", Name: "runfiles"}, HasOverride: true, Matched: name}
		}
		i := strings.LastIndexByte(name, '.')
		if i < 0 {
			return common.JSLookup{Matched: ref.Root}
		}
		name = name[:i]
	}
}

func packageDepth(c *config.Config, rel string) int {
	depth := 0
	for dir := rel; dir != "" && dir != "." && common.IsFile(c, path.Join(dir, "__init__.py")); dir = path.Dir(dir) {
		depth++
	}
	return depth
}

func existingDepth(file *rule.File, rel string) (int, bool) {
	if file == nil {
		return 0, false
	}
	depth := -1
	for _, r := range file.Rules {
		if !isPythonKind(r.Kind()) || r.Kind() == ruffKind {
			continue
		}
		imports := r.AttrStrings("imports")
		if len(imports) == 0 {
			continue
		}
		d := 0
		if imports[0] != "." {
			for _, part := range strings.Split(imports[0], "/") {
				if part != ".." {
					return 0, false
				}
				d++
			}
		}
		if depth >= 0 && d != depth {
			return 0, false
		}
		depth = d
	}
	if depth < 0 || (rel == "" && depth > 0) || depth > len(strings.Split(rel, "/")) {
		return 0, false
	}
	return depth, true
}

func lastParts(rel string, n int) string {
	parts := strings.Split(rel, "/")
	return strings.Join(parts[len(parts)-n:], "/")
}

func importsFor(depth int) []string {
	if depth == 0 {
		return []string{"."}
	}
	return []string{strings.TrimSuffix(strings.Repeat("../", depth), "/")}
}

func importRefs(imps []Import, pkg string) ([]common.ImportRef, error) {
	var refs []common.ImportRef
	for _, imp := range imps {
		module := imp.Module
		if imp.Level > 0 {
			parts := []string{}
			if pkg != "" {
				parts = strings.Split(pkg, ".")
			}
			if imp.Level > len(parts) {
				return nil, fmt.Errorf("relative import %q goes beyond the top-level package", strings.Repeat(".", imp.Level)+imp.Module)
			}
			parts = parts[:len(parts)-imp.Level+1]
			if imp.Module != "" {
				parts = append(parts, imp.Module)
			}
			module = strings.Join(parts, ".")
		}
		specs := []string{module}
		if len(imp.Names) > 0 {
			specs = specs[:0]
			for _, name := range imp.Names {
				specs = append(specs, module+"."+name)
			}
		}
		root, _, _ := strings.Cut(module, ".")
		if imp.Level == 0 && IsStdLib(root) {
			continue
		}
		for _, spec := range specs {
			refs = append(refs, common.ImportRef{Spec: spec, Root: root, Relative: imp.Level > 0, Optional: imp.Optional})
		}
	}
	return refs, nil
}

func mergeRefs(refs []common.ImportRef) []common.ImportRef {
	sort.Slice(refs, func(i, j int) bool { return refs[i].Spec < refs[j].Spec })
	return slices.CompactFunc(refs, func(a, b common.ImportRef) bool { return a == b })
}

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if args.Rel == ".dx" || strings.HasPrefix(args.Rel, ".dx/") {
		return language.GenerateResult{}
	}
	var sources []string
	stubs := make(map[string]bool)
	for _, name := range args.RegularFiles {
		switch {
		case strings.HasSuffix(name, ".py"):
			sources = append(sources, name)
		case strings.HasSuffix(name, ".pyi"):
			stubs[name] = true
		}
	}
	sort.Strings(sources)
	ruff := ruffAt(args.Config)
	if ruff != nil && ruff.err != nil {
		if len(sources) > 0 || common.ExistingRule(args.File, ruffKind, ruffName) != nil {
			rep.Fail(common.InPackage(ruff.rel), "python: %v", ruff.err)
			return language.GenerateResult{}
		}
		ruff = nil
	}
	var result language.GenerateResult
	if ruff != nil && ruff.rel == args.Rel && !ruff.initOwned {
		result.Gen = append(result.Gen, ruffRule(ruff, args.Rel))
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	if len(sources) == 0 {
		return mergeStale(args.Dir, args.File, result)
	}

	depth := packageDepth(args.Config, args.Rel)
	if d, ok := existingDepth(args.File, args.Rel); ok {
		depth = d
	}
	pkgDotted := ""
	if depth > 0 {
		pkgDotted = strings.ReplaceAll(lastParts(args.Rel, depth), "/", ".")
	}
	inPackage := func(src string) bool { return depth > 0 && !IsTestFile(src) && !IsConftest(src) }

	type plan struct {
		name  string
		srcs  []string
		main  string
		test  bool
		entry bool
		plain bool
		tests bool
		refs  []common.ImportRef
	}
	var plans []plan
	pkgIdx := -1
	pkgName, pkgNameErr := common.Normalize(path.Base(args.Rel))
	owned := ownedSources(args.File)
	for _, src := range sources {
		if owned[src] {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: read %s: %v", args.Rel, src, err)
			continue
		}
		module := ParseModule(content)
		imps := module.Imports
		refs, err := importRefs(imps, pkgDotted)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %s: %v", args.Rel, src, err)
			continue
		}
		srcs := []string{src}
		if stub := strings.TrimSuffix(src, ".py") + ".pyi"; stubs[stub] {
			srcs = append(srcs, stub)
		}
		entry := !IsTestFile(src) && IsEntryFile(src)
		if inPackage(src) {
			if owner := ownerName(args.File, libraryKind, src); owner != "" && owner != pkgName {
				idx := slices.IndexFunc(plans, func(p plan) bool { return p.name == owner && !p.test })
				if idx < 0 {
					plans = append(plans, plan{name: owner})
					idx = len(plans) - 1
				}
				split := &plans[idx]
				split.srcs = append(split.srcs, srcs...)
				split.refs = append(split.refs, refs...)
				if split.main == "" {
					split.main = src
				}
				continue
			}
			if pkgIdx < 0 {
				if pkgNameErr != nil {
					rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, pkgNameErr)
					continue
				}
				plans = append(plans, plan{name: pkgName})
				pkgIdx = len(plans) - 1
			}
			pkg := &plans[pkgIdx]
			pkg.srcs = append(pkg.srcs, srcs...)
			pkg.refs = append(pkg.refs, refs...)
			if entry {
				pkg.entry, pkg.main = true, src
			}
			continue
		}
		name, err := TargetName(src)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
			continue
		}
		test := IsTestFile(src)
		kind := libraryKind
		if test {
			kind = testKind
		}
		if owner := ownerName(args.File, kind, src); owner != "" {
			name = owner
		}
		plans = append(plans, plan{name: name, srcs: srcs, main: src, test: test, entry: entry, plain: test && module.RunsMain && unittestOnly(imps, content), tests: module.OnlyTests, refs: refs})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}

	claimants := make([]Claimant, 0, len(plans)*2)
	for _, p := range plans {
		kind := libraryKind
		if p.test {
			kind = testKind
		}
		claimants = append(claimants, Claimant{Name: p.name, Source: p.srcs[0], Kind: kind})
		if p.entry {
			claimants = append(claimants, Claimant{Name: common.BinaryName(p.name), Source: p.main, Kind: binaryKind})
		}
	}
	if err := checkClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}

	conftestDeps := conftestLabels(args.Config, args.Rel, sources)
	plain := common.CustomRunnerTests(args.File, args.OtherGen, testKind, "pytest")
	imports := importsFor(depth)
	for _, p := range plans {
		kind := libraryKind
		p.plain = p.plain && len(conftestDeps) == 0
		refs := p.refs
		if p.test {
			if plain[p.name] && !p.plain {
				old := common.ExistingRule(args.File, testKind, p.name)
				if !p.tests || old == nil || keepsRunner(old) || old.Attr("main") != nil || !slices.Equal(old.AttrStrings("srcs"), p.srcs) {
					continue
				}
				old.DelAttr("runner")
			}
			kind = testKind
			if !p.plain {
				refs = append(slices.Clone(refs), common.ImportRef{Spec: "pytest", Root: "pytest"}, common.ImportRef{Spec: "coverage", Root: "coverage", Optional: true})
			}
		}
		r := rule.NewRule(kind, p.name)
		existing := common.ExistingRule(args.File, kind, p.name)
		srcs := keptSources(args, existing, owned, p.srcs)
		refs = dropLocalRefs(refs, srcs[len(p.srcs):], pkgDotted)
		if expr := existingSrcsExpr(existing); expr != nil {
			r.SetAttr("srcs", preservedExpr{expr})
		} else {
			r.SetAttr("srcs", srcs)
		}
		r.SetAttr("imports", imports)
		if p.plain {
			r.SetAttr("runner", "plain")
		}
		if p.test && len(conftestDeps) > 0 {
			r.SetAttr("deps", conftestDeps)
		}
		if IsConftest(p.main) {
			r.SetAttr("testonly", true)
		}
		keepIgnoredDeps(args, r, refs)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(mergeRefs(refs)))
		if p.entry && !common.CoveredBinary(args.File, binaryKind, common.BinaryName(p.name), servesMain(p.main)) {
			bin := rule.NewRule(binaryKind, common.BinaryName(p.name))
			bin.SetAttr("main", p.main)
			bin.SetAttr("imports", imports)
			bin.SetAttr("deps", []string{":" + p.name})
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapImportSet(nil))
		}
	}
	for _, r := range result.Gen {
		if r.Kind() == ruffKind {
			continue
		}
		if hints := withRuffHint(args.Config, common.ExistingRule(args.File, r.Kind(), r.Name()), ruff, args.Rel); len(hints) > 0 {
			r.SetAttr("aspect_hints", hints)
		}
		if r.Kind() != testKind {
			common.MarkFixtureTestonly(args, r)
		}
	}
	return mergeStale(args.Dir, args.File, result)
}

func keepsRunner(r *rule.Rule) bool {
	comments := r.AttrComments("runner")
	return r.ShouldKeep() || comments != nil && rule.ShouldKeep(&bzl.Ident{Comments: *comments})
}

func keepIgnoredDeps(args language.GenerateArgs, r *rule.Rule, refs []common.ImportRef) {
	if !slices.ContainsFunc(refs, func(ref common.ImportRef) bool {
		return common.MatchingIgnore(args.Config, languageName, ref.Root) != nil
	}) {
		return
	}
	old := common.ExistingRule(args.File, r.Kind(), r.Name())
	if old == nil || old.Attr("deps") == nil {
		return
	}
	expr := old.Attr("deps")
	if len(r.AttrStrings("deps")) == 0 {
		r.SetAttr("deps", expr)
		return
	}
	r.SetAttr("deps", common.UnionStrings(r.AttrStrings("deps"), old.AttrStrings("deps")))
}

var bareTestFunc = regexp.MustCompile(`(?m)^(?:async\s+)?def\s+test`)

func unittestOnly(imps []Import, content []byte) bool {
	usesUnittest := false
	for _, imp := range imps {
		root, _, _ := strings.Cut(imp.Module, ".")
		if imp.Level > 0 {
			continue
		}
		switch root {
		case "pytest", "_pytest":
			return false
		case "unittest":
			usesUnittest = true
		}
	}
	return usesUnittest && !bareTestFunc.Match(content)
}

func conftestLabels(c *config.Config, rel string, sources []string) []string {
	var labels []string
	if slices.ContainsFunc(sources, IsConftest) {
		labels = append(labels, ":conftest")
	}
	for dir := range common.Parents(rel) {
		if common.IsFile(c, path.Join(dir, "conftest.py")) {
			labels = append(labels, "//"+dir+":conftest")
		}
	}
	return labels
}

func claimKind(c Claimant) string {
	if c.Kind != "" {
		return c.Kind
	}
	if IsTestFile(c.Source) {
		return testKind
	}
	return libraryKind
}

type preservedExpr struct{ expr bzl.Expr }

func (p preservedExpr) BzlExpr() bzl.Expr { return p.expr }

func (p preservedExpr) Merge(dst bzl.Expr) bzl.Expr { return dst }

func existingSrcsExpr(existing *rule.Rule) bzl.Expr {
	if existing == nil {
		return nil
	}
	expr := existing.Attr("srcs")
	if _, ok := expr.(*bzl.ListExpr); ok || expr == nil {
		return nil
	}
	return expr
}

func keptSources(args language.GenerateArgs, existing *rule.Rule, owned map[string]bool, srcs []string) []string {
	if existing == nil {
		return srcs
	}
	out := slices.Clone(srcs)
	for _, src := range existing.AttrStrings("srcs") {
		if slices.Contains(out, src) {
			continue
		}
		if strings.HasPrefix(src, ":") || strings.HasPrefix(src, "//") || strings.HasPrefix(src, "@") {
			out = append(out, src)
			continue
		}
		if !owned[src] {
			continue
		}
		if _, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(src))); err == nil {
			out = append(out, src)
		}
	}
	return out
}

func dropLocalRefs(refs []common.ImportRef, srcs []string, pkgDotted string) []common.ImportRef {
	var modules []string
	for _, src := range srcs {
		if !strings.HasSuffix(src, ".py") || strings.Contains(src, ":") {
			continue
		}
		module := strings.ReplaceAll(strings.TrimSuffix(src, ".py"), "/", ".")
		if pkgDotted != "" {
			module = pkgDotted + "." + module
		}
		modules = append(modules, module)
	}
	return slices.DeleteFunc(slices.Clone(refs), func(ref common.ImportRef) bool {
		return slices.ContainsFunc(modules, func(m string) bool {
			return ref.Spec == m || strings.HasPrefix(ref.Spec, m+".")
		})
	})
}

func ownedSources(file *rule.File) map[string]bool {
	owned := make(map[string]bool)
	if file == nil {
		return owned
	}
	handwritten := common.ExportedFiles(file)
	for _, r := range file.Rules {
		srcs := r.AttrStrings("srcs")
		if m := r.AttrString("main"); m != "" {
			srcs = append(srcs, m)
		}
		switch {
		case !isPythonKind(r.Kind()) && (strings.HasPrefix(r.Kind(), "py_") || strings.HasPrefix(r.Kind(), "python_")):
			for _, s := range srcs {
				owned[s] = true
			}
		case r.Kind() == binaryKind:
			for _, s := range r.AttrStrings("srcs") {
				handwritten[s] = true
			}
		case r.Kind() == testKind:
			for _, s := range srcs {
				if !IsTestFile(s) {
					handwritten[s] = true
				}
			}
		}
	}
	for s := range handwritten {
		if ownerName(file, libraryKind, s) == "" && (!IsTestFile(s) || ownerName(file, testKind, s) == "") {
			owned[s] = true
		}
	}
	return owned
}

func isPythonKind(kind string) bool {
	_, ok := pythonKinds[kind]
	return ok
}

func checkClaims(file *rule.File, other []*rule.Rule, claimants []Claimant) error {
	filled := make([]Claimant, len(claimants))
	for i, c := range claimants {
		c.Kind = claimKind(c)
		filled[i] = c
	}
	return common.CheckClaims(file, other, filled)
}

func servesMain(main string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if m := r.AttrString("main"); m != "" {
			return m == main
		}
		return slices.Contains(r.AttrStrings("srcs"), main)
	}
}

func ownerName(file *rule.File, kind, src string) string {
	if file == nil {
		return ""
	}
	for _, r := range file.Rules {
		if r.Kind() == kind && slices.Contains(r.AttrStrings("srcs"), src) {
			return r.Name()
		}
	}
	return ""
}

func handwrittenLibrary(dir string, r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if len(srcs) == 0 {
		return true
	}
	return slices.ContainsFunc(srcs, func(src string) bool {
		if strings.HasPrefix(src, ":") || strings.HasPrefix(src, "@") || strings.HasPrefix(src, "//") {
			return true
		}
		_, err := os.Stat(filepath.Join(dir, filepath.FromSlash(src)))
		return err == nil
	})
}

func mergeStale(dir string, file *rule.File, result language.GenerateResult) language.GenerateResult {
	return common.MergeStaleOwned(file, result, pythonKinds, func(r *rule.Rule) bool {
		switch r.Kind() {
		case libraryKind:
			return !handwrittenLibrary(dir, r)
		case testKind:
			return r.AttrString("runner") == ""
		case binaryKind:
			return common.GeneratedBinary(r, "deps")
		case ruffKind:
			return r.AttrString("tool") == ruffTool
		}
		return true
	})
}

func init() { common.RegisterLanguage(NewLanguage) }
