package python

import (
	"cmp"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	languageName = "python"
	libraryKind  = "python_library"
	clientKind   = "api_spec_python_client"
	testKind     = "python_test"
	binaryKind   = "python_binary"
	benchKind    = "python_bench"

	pytestImport   = "pytest"
	coverageImport = "coverage"
	benchImport    = "pytest_benchmark"

	conftestImport = "conftest"
	runfilesImport = "python.runfiles"
)

// The rule gives no deps of its own, so the importing target lists what the generated code imports.
var clientImports = []string{"attrs", "httpx"}

var pythonKinds = map[string]rule.KindInfo{
	libraryKind: readingKindInfo(),
	clientKind:  {},
	testKind:    readingKindInfo(),
	benchKind:   readingKindInfo(),
	binaryKind:  binaryKindInfo(),
	ruffKind:    ruffKindInfo(),
	extensionKind: {
		NonEmptyAttrs:  map[string]bool{"library": true, "srcs": true},
		MergeableAttrs: map[string]bool{"pyi_srcs": true, "imports": true, "deps": true},
		ResolveAttrs:   map[string]bool{"deps": true, "library": true},
	},
	metadataKind: {
		NonEmptyAttrs:  map[string]bool{"distribution": true},
		MergeableAttrs: map[string]bool{"distribution": true, "version": true, "entry_points": true},
	},
}

func configureTools(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	configureRuff(c, rel, f, rep)
	configurePytest(c, rel, f, rep)
	configureMetadata(c, rel, rep)
}

func ruffKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"tool"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"main"},
		NonEmptyAttrs: map[string]bool{"deps": true},
		MergeableAttrs: map[string]bool{
			"main":         true,
			"main_module":  true,
			"entry_point":  true,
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
		ExtraKinds:     []string{testKind, binaryKind, ruffKind, clientKind, metadataKind, extensionKind},
		KindDefs:       map[string]string{ruffKind: nativeDefs, clientKind: "api_spec:defs.bzl"},
		ConfigureExt:   configureTools,
		Kinds:          pythonKinds,
		DefsPackage:    "python:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(name string) bool { return strings.HasSuffix(name, ".py") },
		Places:         func(name string) bool { return common.HasExt(name, SupportedExts) },
		IsStdLib:       IsStdLib,
		Find:           findModule,
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		External:       "python",
		Derives:        func(_ *config.Config, dep label.Label) bool { return dep == runfilesLibrary },
		Generate:       generateRules,
	})}
}

var runfilesLibrary = label.Label{Repo: "rules_python", Pkg: "python/runfiles", Name: "runfiles"}

func (l *pythonLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() == clientKind {
		module := cmp.Or(r.AttrString("out"), r.Name())
		return []resolve.ImportSpec{{Lang: languageName, Imp: module}, clientSpec(module)}
	}
	extension := r.Kind() == extensionKind
	if r.Kind() != libraryKind && !extension {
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
	var specs, provided []resolve.ImportSpec
	srcs := common.LocalSources(f, r, "srcs")
	for _, src := range srcs {
		p := path.Join(pkg, src)
		if IsTestFile(p) {
			continue
		}
		stub := strings.HasSuffix(src, ".pyi")
		if stub && slices.Contains(srcs, strings.TrimSuffix(src, "i")) {
			continue
		}
		if !stub && !strings.HasSuffix(src, ".py") {
			continue
		}
		if IsConftest(src) && !inPythonPackage(c, path.Dir(p)) {
			specs = append(specs, conftestSpec(path.Dir(p)))
		}
		repoModule := ""
		if root != "" {
			if !stub {
				repoModule = strings.TrimSuffix(strings.ReplaceAll(strings.TrimSuffix(p, ".py"), "/", "."), ".__init__")
			}
			var ok bool
			if p, ok = strings.CutPrefix(p, root+"/"); !ok {
				continue
			}
		}
		if stub {
			module := strings.ReplaceAll(strings.TrimSuffix(p, ".pyi"), "/", ".")
			specs = append(specs, stubSpec(module))
			provided = append(provided, resolve.ImportSpec{Lang: languageName, Imp: module})
			continue
		}
		module := strings.ReplaceAll(strings.TrimSuffix(p, ".py"), "/", ".")
		if module == "__init__" || module == conftestImport {
			continue
		}
		module = strings.TrimSuffix(module, ".__init__")
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: module})
		if repoModule != "" {
			specs = append(specs, repoPathSpec(repoModule))
		}
	}
	if extension {
		module := path.Join(pkg, extensionModule(r))
		if root != "" {
			module = strings.TrimPrefix(module, root+"/")
		}
		module = strings.ReplaceAll(module, "/", ".")
		if r.Attr("srcs") == nil {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: module})
		} else {
			specs = append(specs, sourceExtensionSpec(module))
			provided = append(provided, resolve.ImportSpec{Lang: languageName, Imp: module})
		}
	}
	l.Indexed(r, f, slices.Concat(specs, provided))
	return specs
}

func (l *pythonLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	result := l.SingleLang.GenerateRules(args)
	common.RecordImports(args, result, l.resolveSpec)
	return result
}

func (l *pythonLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	common.ResolveSingle(c, ix, r, raw, from, l.resolveSpec(c, r, raw, from))
	if r.Kind() == testKind || r.Kind() == binaryKind {
		addParentPackages(c, ix, r, from)
	}
	resolveMaturin(c, ix, r, from)
	resolveReads(c, ix, r, from)
	addStubDistributions(c, r, from)
	setDepGroup(c, r, from)
}

func (l *pythonLang) resolveSpec(c *config.Config, r *rule.Rule, raw any, from label.Label) common.ResolveSpec {
	spec := l.ResolveSpecFor(c, r, from)
	spec.OwnPackageFirst = true
	external := spec.External
	locked := func(ref common.ImportRef) bool {
		if external == nil || ref.Relative {
			return false
		}
		labels, _ := common.ExternalLabels(c, languageName, ref.Root)
		return len(labels) > 0
	}
	spec.Find = func(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
		found := findModule(c, ix, ref)
		if importsConftest(ref) && !found.HasOverride && len(found.Matches) == 0 {
			found.Matches = nearestConftest(c, ix, r, from)
		}
		if !found.HasOverride && len(found.Matches) == 0 && !locked(ref) {
			found.Matches = findByPrefix(c, ix, ref, stubSpec)
		}
		if !found.HasOverride && len(found.Matches) == 0 {
			found.Matches = findByPrefix(c, ix, ref, sourceExtensionSpec)
		}
		if !found.HasOverride && len(found.Matches) == 0 && !ref.Relative {
			found.Matches = findByPrefix(c, ix, ref, repoPathSpec)
		}
		if external != nil && len(ix.FindRulesByImportWithConfig(c, clientSpec(found.Matched), languageName)) > 0 {
			for _, name := range clientImports {
				if labels, _ := external(name); len(labels) == 1 {
					found.With = append(found.With, labels[0])
				}
			}
		}
		return found
	}
	if group := r.AttrString(depGroupAttr); external != nil && group != "" {
		optional := onlyOptional(raw)
		spec.External = func(name string) ([]label.Label, string) {
			labels, hint := external(name)
			if !optional[name] {
				return labels, hint
			}
			return slices.DeleteFunc(slices.Clone(labels), func(l label.Label) bool {
				_, problem := common.PythonDepGroup(c, from.Pkg, group, []label.Label{l})
				return problem != ""
			}), hint
		}
	}
	if onlyImpliesCoverage(raw) {
		lookup := spec.External
		spec.External = func(name string) ([]label.Label, string) {
			if name != coverageImport {
				return lookup(name)
			}
			var labels []label.Label
			for _, hub := range pytestHubs(c, lookup) {
				labels = append(labels, common.ExternalLabelsBeside(c, languageName, hub, pytestImport, coverageImport)...)
			}
			return labels, ""
		}
	}
	return spec
}

func stubSpec(module string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "stub:" + module}
}

func sourceExtensionSpec(module string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "extension:" + module}
}

func repoPathSpec(module string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "path:" + module}
}

func findByPrefix(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef, spec func(string) resolve.ImportSpec) []resolve.FindResult {
	for name := cmp.Or(ref.Spec, ref.Root); ; {
		if matches := ix.FindRulesByImportWithConfig(c, spec(name), languageName); len(matches) > 0 {
			return matches
		}
		i := strings.LastIndexByte(name, '.')
		if i < 0 {
			return nil
		}
		name = name[:i]
	}
}

// Why: a dependency that the dep_group lacks keeps the target from building, which is worse than an optional import that fails.
func onlyOptional(raw any) map[string]bool {
	refs, _ := common.UnwrapRefImportSet(raw)
	optional := make(map[string]bool)
	for _, ref := range refs {
		if seen, ok := optional[ref.Root]; !ok || seen {
			optional[ref.Root] = ref.Optional
		}
	}
	return optional
}

func onlyImpliesCoverage(raw any) bool {
	refs, _ := common.UnwrapRefImportSet(raw)
	implied := false
	for _, ref := range refs {
		if ref.Root != coverageImport {
			continue
		}
		if !ref.Implied {
			return false
		}
		implied = true
	}
	return implied
}

func pytestHubs(c *config.Config, lookup func(string) ([]label.Label, string)) []string {
	if mapped, ok := common.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: pytestImport}, languageName); ok {
		return []string{mapped.Repo}
	}
	var hubs []string
	labels, _ := lookup(pytestImport)
	for _, found := range labels {
		hubs = append(hubs, found.Repo)
	}
	return hubs
}

func findModule(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
	name := ref.Spec
	if name == "" {
		name = ref.Root
	}
	for {
		imp := resolve.ImportSpec{Lang: languageName, Imp: name}
		if override, ok := common.FindRuleWithOverride(c, imp, languageName); ok {
			return common.JSLookup{Override: override, HasOverride: true, Matched: name}
		}
		if matches := ix.FindRulesByImportWithConfig(c, imp, languageName); len(matches) > 0 {
			return common.JSLookup{Matches: matches, Matched: name}
		}
		if name == runfilesImport {
			return common.JSLookup{Override: runfilesLibrary, HasOverride: true, Matched: name}
		}
		i := strings.LastIndexByte(name, '.')
		if i < 0 {
			return common.JSLookup{Matched: ref.Root}
		}
		name = name[:i]
	}
}

func importsConftest(ref common.ImportRef) bool {
	return ref.Root == conftestImport && !ref.Relative
}

func clientSpec(module string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: clientKind + " " + module}
}

func conftestSpec(dir string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: "//" + strings.TrimPrefix(dir, ".") + ":" + conftestImport}
}

func nearestConftest(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, from label.Label) []resolve.FindResult {
	for dir := range common.Ancestors(from.Pkg) {
		matches := ix.FindRulesByImportWithConfig(c, conftestSpec(dir), languageName)
		if len(matches) == 0 {
			continue
		}
		importsItself := matches[0].Label.Equal(from) && !slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool { return !IsConftest(src) })
		if importsItself {
			return nil
		}
		return matches
	}
	return nil
}

func inPythonPackage(c *config.Config, dir string) bool {
	return common.IsFile(c, path.Join(dir, "__init__.py"))
}

func packageDepth(c *config.Config, rel string) int {
	depth := 0
	for dir := rel; dir != "" && dir != "." && inPythonPackage(c, dir); dir = path.Dir(dir) {
		depth++
	}
	return depth
}

func enclosingDepth(c *config.Config, rel string, depth int) (int, bool) {
	for parts := strings.Split(rel, "/"); depth < len(parts); depth++ {
		if above := packageDepth(c, strings.Join(parts[:len(parts)-depth], "/")); above > 0 {
			return depth + above, true
		}
	}
	return 0, false
}

func spanningDepth(c *config.Config, rel string, depth int, highest func() int) int {
	highest = sync.OnceValue(highest)
	wider, ok := enclosingDepth(c, rel, depth)
	if !ok || highest() <= depth {
		return depth
	}
	for ok && highest() > wider {
		wider, ok = enclosingDepth(c, rel, wider)
	}
	if !ok {
		return depth
	}
	return wider
}

func dottedPackage(rel string, depth int) string {
	if depth == 0 {
		return ""
	}
	return strings.ReplaceAll(lastParts(rel, depth), "/", ".")
}

func highestLevel(imps []Import) int {
	level := 0
	for _, imp := range imps {
		level = max(level, imp.Level)
	}
	return level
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
			for part := range strings.SplitSeq(imports[0], "/") {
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
			refs = append(refs, common.ImportRef{Spec: spec, Root: root, Relative: imp.Level > 0, Optional: imp.Optional || imp.Level == 0 && addedToStdLibLater(root)})
			if extra := undeclaredRequirement(spec); imp.Level == 0 && extra != "" {
				refs = append(refs, common.ImportRef{Spec: extra, Root: extra, Optional: true, Implied: true})
			}
		}
	}
	return refs, nil
}

// Why: these modules raise at import without a distribution that no requirement of theirs names.
var undeclaredRequirements = map[string]string{
	"fastapi.testclient":   "httpx",
	"starlette.testclient": "httpx",
}

func undeclaredRequirement(spec string) string {
	for module, distribution := range undeclaredRequirements {
		if spec == module || strings.HasPrefix(spec, module+".") {
			return distribution
		}
	}
	return ""
}

func importRoot(rel string, depth int) string {
	for range depth {
		rel = path.Dir(rel)
	}
	return rel
}

type stdlibClash struct{ module, file string }

func stdlibClashes(c *config.Config, root, importer string, imps []Import) []stdlibClash {
	var clashes []stdlibClash
	for _, imp := range imps {
		name, _, _ := strings.Cut(imp.Module, ".")
		if imp.Level > 0 || !IsStdLib(name) || slices.Contains(siteHooks, name) || strings.HasPrefix(name, "__") {
			continue
		}
		for _, file := range []string{path.Join(root, name+".py"), path.Join(root, name, "__init__.py")} {
			clash := stdlibClash{name, file}
			if file != importer && common.IsFile(c, file) && !slices.Contains(clashes, clash) {
				clashes = append(clashes, clash)
			}
		}
	}
	return clashes
}

func mergeRefs(refs []common.ImportRef) []common.ImportRef {
	sort.Slice(refs, func(i, j int) bool { return refs[i].Spec < refs[j].Spec })
	return slices.CompactFunc(refs, func(a, b common.ImportRef) bool { return a == b })
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	args, _, joined := packageRoots.Join(args, kinds, languageName, rep)
	if !joined {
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
	tests := testSources(args, sources)
	sourceKind := func(src string) string {
		if tests[src] {
			return testKind
		}
		return libraryKind
	}
	depth := packageDepth(args.Config, args.Rel)
	superseded := supersededByPackage(args)
	current := common.WithoutStale(args, pythonKinds, superseded)
	if d, ok := existingDepth(current.File, args.Rel); ok {
		depth = d
	}
	pkgName, pkgNameErr := common.Normalize(path.Base(args.Rel))
	owners := common.FileOwners(args, pythonKinds)
	held := heldSources(owners, tests)
	inPackage := func(src string) bool { return depth > 0 && !tests[src] && !IsConftest(src) }
	conventionalName := func(src string) (string, error) {
		if inPackage(src) {
			return pkgName, pkgNameErr
		}
		return sourceTargetName(src)
	}
	leftAlone := func(src, kind string) bool {
		conventional, err := conventionalName(src)
		if err != nil {
			conventional = ""
		}
		return held[src] || owners.Hidden(src, kind, conventional)
	}
	depth = spanningDepth(args.Config, args.Rel, depth, func() int {
		level := 0
		for _, src := range sources {
			if leftAlone(src, sourceKind(src)) {
				continue
			}
			if content, err := common.ReadSource(filepath.Join(args.Dir, src)); err == nil {
				level = max(level, highestLevel(ParseModule(content).Imports)-strings.Count(src, "/"))
			}
		}
		return level
	})
	pkgDotted := dottedPackage(args.Rel, depth)
	rep.Adopt(adoption(args, pkgDotted))
	ruff := ruffAt(args.Config)
	var result language.GenerateResult
	if ruff.bindsIn(args.Rel) {
		result.Gen = append(result.Gen, ruffRule(ruff))
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	}
	pytest := pytestAt(args.Config)
	if pytest.bindsIn(args.Rel) {
		result.Gen = append(result.Gen, pytestRule(pytest))
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
	} else if old := common.ExistingRule(args.File, filegroupKind, pytestName); old != nil && generatedPytestRule(old) {
		result.Empty = append(result.Empty, rule.NewRule(filegroupKind, pytestName))
	}
	metadata := metadataAt(args.Config)
	if metadata.bindsIn(args.Rel) {
		result.Gen = append(result.Gen, metadataRule(metadata))
		result.Imports = append(result.Imports, common.WrapImportSet(nil))
		for _, s := range firstPartyScripts(args, metadata, sources) {
			bin, refs, err := s.rule()
			if err != nil {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
				return language.GenerateResult{}
			}
			bin.SetAttr("imports", importsFor(depth))
			needDepGroup(args, bin)
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(refs))
		}
	} else if common.ExistingRule(args.File, metadataKind, metadataName) != nil {
		result.Empty = append(result.Empty, rule.NewRule(metadataKind, metadataName))
	}
	if len(sources) == 0 {
		return mergeStale(args, result, tests)
	}

	writes := packagePrograms{args: args, inPackage: inPackage, files: make(map[string]program, len(sources))}

	type plan struct {
		name     string
		srcs     []string
		test     bool
		programs []program
		plain    bool
		tests    bool
		refs     []common.ImportRef
	}
	var plans []plan
	for _, src := range sources {
		writes.files[src] = program{}
	}
	for _, src := range sources {
		if file := path.Join(args.Rel, src); namedLikeTest(file) && misnamedIn(args.Dir, src, file) {
			rep.Fail(common.InPackage(args.Rel), "python: %s holds tests, and test files are tests/test_*.py: %s", file, testMove(args.Config, file, projectDir(args.Config, args.Rel)))
		}
		test, kind := tests[src], sourceKind(src)
		if leftAlone(src, kind) {
			continue
		}
		names, _ := owners.Names(src, kind)
		names = slices.DeleteFunc(names, func(name string) bool {
			old := common.ExistingRule(args.File, libraryKind, name)
			return old != nil && superseded(old)
		})
		conventional, nameErr := conventionalName(src)
		if nameErr == nil && !test {
			conventional = apartFromOtherLanguages(args, conventional)
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: read %s: %v", args.Rel, src, err)
			continue
		}
		module := ParseModule(content)
		if module.Broken {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %s does not parse, so its imports are unknown; fix its syntax or exclude it", args.Rel, src)
			continue
		}
		imps := module.Imports
		refs, err := importRefs(imps, packageOf(src, pkgDotted))
		if err != nil {
			hint := ""
			if marker := path.Join(args.Rel, path.Dir(src), "__init__.py"); !common.IsFile(args.Config, marker) {
				hint = "; add " + marker + " to make this folder a package"
			}
			rep.Fail(common.InPackage(args.Rel), "python: %s: %s: %v%s", args.Rel, src, err, hint)
			continue
		}
		for _, clash := range stdlibClashes(args.Config, importRoot(args.Rel, depth), path.Join(args.Rel, src), imps) {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %s imports the standard library module %s, and %s has the same name, so which one loads depends on how Python starts; rename %s", args.Rel, src, clash.module, clash.file, clash.file)
		}
		srcs := []string{src}
		if stub := strings.TrimSuffix(src, ".py") + ".pyi"; stubs[stub] {
			srcs = append(srcs, stub)
		}
		joins := inPackage(src) || len(names) > 0
		if len(names) == 0 {
			if nameErr != nil {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, nameErr)
				continue
			}
			names = []string{conventional}
		}
		var prog program
		if !test && mayBeProgram(src) {
			prog = programOf(src, module, inPackage(src))
			prog.library, prog.tied = writes.libraryFor(owners, src, names, conventional)
		}
		plain := test && module.RunsMain && unittestOnly(imps, content)
		for _, name := range names {
			idx := slices.IndexFunc(plans, func(p plan) bool { return joins && p.name == name && p.test == test })
			if idx < 0 {
				idx = len(plans)
				plans = append(plans, plan{name: name, test: test, plain: plain, tests: module.OnlyTests})
			}
			p := &plans[idx]
			p.srcs = append(p.srcs, srcs...)
			p.refs = append(p.refs, refs...)
			p.plain = p.plain && plain
			p.tests = p.tests && module.OnlyTests
			if prog.src != "" && prog.library == name {
				p.programs = append(p.programs, prog)
			}
		}
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}

	claimants := make([]Claimant, 0, len(plans)*2)
	yielded := make(map[string]bool)
	for _, p := range plans {
		kind := libraryKind
		if p.test {
			kind = testKind
		}
		claimants = append(claimants, Claimant{Name: p.name, Source: p.srcs[0], Kind: kind})
	}
	binaries := make([][]program, len(plans))
	for i, p := range plans {
		programs, err := writes.claim(p.name, p.programs)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		binaries[i] = programs
	}
	for i := range binaries {
		binaries[i] = slices.DeleteFunc(binaries[i], func(prog program) bool {
			existing := common.ExistingRule(args.File, binaryKind, prog.binary)
			holder, covered := common.OwnMain(args, pythonKinds, existing, prog.src, writes.by(existing))
			if covered || common.CoveredBinary(args, pythonKinds, binaryKind, prog.binary, prog.src) {
				return true
			}
			if prog.tied != nil {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, prog.tied)
				return true
			}
			claimants = append(claimants, Claimant{Name: prog.binary, Source: path.Join(args.Rel, prog.src), Kind: binaryKind, Holder: holder, Yield: func() { yielded[prog.src] = true }})
			return false
		})
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	left := common.WithoutStale(args, pythonKinds, staleRules(args, tests))
	if err := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claimants)); err != nil {
		rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}

	conftestDeps := conftestLabels(args.Config, args.Rel, sources)
	plain := common.CustomRunnerTests(args.File, args.OtherGen, testKind, "pytest")
	imports := importsFor(depth)
	data, dataErr := filesBesideSources(args, rep)
	if dataErr != nil {
		rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, dataErr)
		return language.GenerateResult{}
	}
	var packagesBelow []string
	if inTestDirectory(args.Rel) {
		var err error
		if packagesBelow, err = packagesWithData(args); err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
			return language.GenerateResult{}
		}
	}
	entries := common.NewEntries(args, pythonKinds)
	conftestHere := slices.ContainsFunc(sources, IsConftest)
	for i, p := range plans {
		kind := libraryKind
		p.plain = p.plain && len(conftestDeps) == 0
		refs := p.refs
		if p.test {
			if plain[p.name] && !p.plain {
				old := common.ExistingRule(args.File, testKind, p.name)
				if !p.tests || old == nil || common.KeptAttr(old, "runner") || old.Attr("main") != nil || !slices.Equal(old.AttrStrings("srcs"), p.srcs) {
					continue
				}
				old.DelAttr("runner")
			}
			kind = testKind
			if !p.plain {
				refs = append(slices.Clone(refs), pytestRefs...)
			}
		}
		r := rule.NewRule(kind, p.name)
		existing := common.ExistingRule(args.File, kind, p.name)
		srcs := keptSources(args, existing, held, p.srcs)
		kept := srcs[len(p.srcs):]
		needed, err := keptRefs(args, kept, pkgDotted)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		refs = slices.Concat(dropLocalRefs(refs, kept, pkgDotted), dropLocalRefs(needed, srcs, pkgDotted))
		if p.test && !p.plain {
			settings, settingsErr := djangoRefs(args.Config, pytest.rel, pytest.settings)
			if settingsErr != nil {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, settingsErr)
				return language.GenerateResult{}
			}
			refs = append(refs, settings...)
			refs = append(refs, enclosingPackageRefs(args.Config, args.Rel)...)
			for _, dir := range packagesBelow {
				refs = append(refs, packageRef(args.Config, dir))
			}
		}
		r.SetAttr("srcs", srcs)
		r.SetAttr("imports", imports)
		if p.plain {
			r.SetAttr("runner", "plain")
		}
		var deps []string
		if p.test {
			deps = conftestDeps
		}
		if deps = metadata.deps(args.Rel, deps); len(deps) > 0 {
			r.SetAttr("deps", deps)
		}
		if slices.ContainsFunc(p.srcs, IsConftest) || !p.test && usesConftest(args.Config, args.Rel, refs) {
			r.SetAttr("testonly", true)
		}
		needDepGroup(args, r)
		if slices.Contains(p.srcs, "__init__.py") {
			common.MarkProgramLibrary(r)
		}
		keepIgnoredDeps(args, r, refs)
		var read []string
		if p.test && !conftestHere && inTestDirectory(args.Rel) || !p.test && slices.ContainsFunc(p.srcs, readsBeside) {
			read = data
		}
		if p.test && !p.plain {
			read = pytest.data(args.Rel, read)
		}
		local, outside := ownReads(args, p.srcs, rep)
		if len(local) > 0 {
			read = slices.Compact(slices.Sorted(slices.Values(slices.Concat(read, local))))
		}
		if len(outside) > 0 {
			r.SetPrivateAttr(outsideReadsKey, outside)
		}
		setData(entries, r, read)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(mergeRefs(refs)))
		for _, prog := range binaries[i] {
			if yielded[prog.src] {
				continue
			}
			bin := rule.NewRule(binaryKind, prog.binary)
			bin.SetAttr("main", prog.src)
			if prog.asModule {
				bin.SetAttr("main_module", moduleName(prog.src, pkgDotted))
			}
			bin.SetAttr("imports", imports)
			bin.SetAttr("deps", []string{":" + p.name})
			common.InheritTestonly(args.File, pythonKinds[libraryKind], r, bin)
			needDepGroup(args, bin)
			common.NoticeUnplacedOf(bin)
			settings, settingsErr := djangoRefs(args.Config, args.Rel, prog.settings)
			if settingsErr != nil {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, settingsErr)
				return language.GenerateResult{}
			}
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(mergeRefs(settings)))
		}
	}
	extension, stubRefs, err := maturinRule(args, pkgDotted, result.Gen)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "python: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	if extension != nil {
		extension.SetAttr("imports", imports)
		needDepGroup(args, extension)
		result.Gen = append(result.Gen, extension)
		result.Imports = append(result.Imports, common.WrapRefImportSet(mergeRefs(stubRefs)))
	}
	for _, r := range result.Gen {
		if r.Kind() == ruffKind || r.Kind() == filegroupKind || r.Kind() == metadataKind {
			continue
		}
		if hints := withRuffHint(common.ExistingRule(args.File, r.Kind(), r.Name()), ruff, args.Rel); len(hints) > 0 {
			r.SetAttr("aspect_hints", hints)
		}
		if r.Kind() != testKind {
			common.MarkFixtureTestonly(args, r)
		}
	}
	return mergeStale(args, result, tests)
}

func enclosingPackageRefs(c *config.Config, rel string) []common.ImportRef {
	var refs []common.ImportRef
	for dir := rel; dir != "" && dir != "." && inPythonPackage(c, dir); dir = path.Dir(dir) {
		refs = append(refs, packageRef(c, dir))
	}
	return refs
}

func packageRef(c *config.Config, dir string) common.ImportRef {
	module := dottedPackage(dir, packageDepth(c, dir))
	root, _, _ := strings.Cut(module, ".")
	return common.ImportRef{Spec: module, Root: root, Optional: true}
}

func readsBeside(src string) bool { return IsConftest(src) || path.Base(src) == "__init__.py" }

func inTestDirectory(rel string) bool {
	return slices.ContainsFunc(strings.Split(rel, "/"), func(part string) bool { return part == "test" || part == "tests" })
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
	listed := common.ListedStrings(expr)
	left := slices.DeleteFunc(slices.Clone(listed), func(dep string) bool { return lostItsSources(args.Config, args.Rel, dep) })
	if len(r.AttrStrings("deps")) == 0 && len(left) == len(listed) {
		r.SetAttr("deps", expr)
		return
	}
	from := label.New(args.Config.RepoName, args.Rel, r.Name())
	if deps := common.UnionLabels(from, left, r.AttrStrings("deps")); len(deps) > 0 {
		r.SetAttr("deps", deps)
	}
}

func lostItsSources(c *config.Config, rel, dep string) bool {
	target, err := label.Parse(dep)
	if err != nil {
		return false
	}
	target = target.Abs(c.RepoName, rel)
	if target.Repo != "" && target.Repo != c.RepoName {
		return false
	}
	file := common.BuildFile(c, target.Pkg)
	if file == nil {
		return false
	}
	outputs := common.RuleOutputs(file.Rules...)
	return slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		srcs := r.AttrStrings("srcs")
		return r.Name() == target.Name && len(srcs) > 0 && !slices.ContainsFunc(srcs, func(src string) bool {
			return path.Ext(src) != ".py" || strings.Contains(src, ":") || outputs[src] || common.IsFile(c, path.Join(target.Pkg, src))
		})
	})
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

func usesConftest(c *config.Config, rel string, refs []common.ImportRef) bool {
	return slices.ContainsFunc(refs, func(ref common.ImportRef) bool {
		parts := strings.Split(ref.Spec, ".")
		last := slices.Index(parts, conftestImport)
		if last < 0 {
			return false
		}
		module := parts[:last+1]
		if _, mapped := common.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: strings.Join(module, ".")}, languageName); mapped {
			return false
		}
		for root := range common.Ancestors(rel) {
			if !inPythonPackage(c, root) && common.IsFile(c, path.Join(root, path.Join(module...)+".py")) {
				return true
			}
		}
		return false
	})
}

func keptSources(args language.GenerateArgs, existing *rule.Rule, held map[string]bool, srcs []string) []string {
	if existing == nil {
		return srcs
	}
	out := slices.Clone(srcs)
	for _, src := range common.LocalSources(args.File, existing, "srcs") {
		if slices.Contains(out, src) || !held[src] {
			continue
		}
		if _, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(src))); err == nil {
			out = append(out, src)
		}
	}
	return out
}

func keptRefs(args language.GenerateArgs, srcs []string, pkgDotted string) ([]common.ImportRef, error) {
	var refs []common.ImportRef
	for _, src := range srcs {
		if !strings.HasSuffix(src, ".py") {
			continue
		}
		content, err := common.ReadSource(filepath.Join(args.Dir, filepath.FromSlash(src)))
		if err != nil {
			return nil, fmt.Errorf("read %s: %w", src, err)
		}
		found, err := importRefs(ParseModule(content).Imports, packageOf(src, pkgDotted))
		if err != nil {
			continue
		}
		for _, ref := range found {
			ref.Optional = true
			refs = append(refs, ref)
		}
	}
	return refs, nil
}

func localModules(srcs []string, pkgDotted string) []string {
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
	return modules
}

func dropLocalRefs(refs []common.ImportRef, srcs []string, pkgDotted string) []common.ImportRef {
	modules := localModules(srcs, pkgDotted)
	return slices.DeleteFunc(slices.Clone(refs), func(ref common.ImportRef) bool {
		return slices.ContainsFunc(modules, func(m string) bool {
			return ref.Spec == m || strings.HasPrefix(ref.Spec, m+".")
		})
	})
}

func heldSources(owners *common.Owners, tests map[string]bool) map[string]bool {
	held := owners.Where(func(o common.Owner) bool {
		switch {
		case !o.Ours() || !strings.HasPrefix(o.Kind, "python_") || o.Kind == libraryKind || o.Kind == testKind:
			return false
		case o.Kind == binaryKind:
			return o.Attr == "srcs"
		}
		return true
	})
	for file := range owners.Where(func(o common.Owner) bool { return o.Ours() && o.Kind == testKind }) {
		held[file] = held[file] || !tests[file]
	}
	maps.DeleteFunc(held, func(file string, held bool) bool {
		return !held || slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool {
			return o.Ours() && (o.Kind == libraryKind || o.Kind == testKind && tests[file])
		})
	})
	return held
}

func isPythonKind(kind string) bool {
	_, ok := pythonKinds[kind]
	return ok
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, tests map[string]bool) language.GenerateResult {
	return common.MergeStaleOwned(args, result, pythonKinds, staleRules(args, tests))
}

func staleRules(args language.GenerateArgs, tests map[string]bool) func(*rule.Rule) bool {
	lostOwnFile := common.LostRule(args, pythonKinds, func(file string) bool { return strings.HasSuffix(file, ".py") }, func(r *rule.Rule, files []string) bool {
		module := strings.TrimSuffix(files[0], "i")
		name, err := TargetName(module)
		nested, nestedErr := sourceTargetName(module)
		return err == nil && nestedErr == nil && (name == r.Name() || nested == r.Name()) && common.AllMatch(files, func(file string) bool { return file == module || file == module+"i" })
	})
	lostProgram := common.LostProgram(args, pythonKinds)
	generatedFor := generatedSource(args)
	superseded := supersededByPackage(args)
	return func(r *rule.Rule) bool {
		switch r.Kind() {
		case extensionKind:
			return false
		case libraryKind:
			return common.OwnsByName(args, "")(r) || lostOwnFile(r) || tests[generatedFor(r)] || superseded(r)
		case testKind:
			return r.AttrString("runner") == "" && (!common.HasSourcesOnDisk(args, r) || IsTestFile(path.Join(args.Rel, generatedFor(r)))) || r.AttrString("runner") == "plain" && lostOwnFile(r)
		case benchKind:
			return !common.HasSourcesOnDisk(args, r)
		case binaryKind:
			if target := r.AttrString(entryPointAttr); target != "" {
				return !common.Commented(args.File, r) && droppedScript(args, target)
			}
			return lostProgram(r)
		case ruffKind:
			return generatedRuffRule(r)
		}
		return true
	}
}

func generatedSource(args language.GenerateArgs) func(*rule.Rule) string {
	entries := common.NewEntries(args, pythonKinds)
	return func(r *rule.Rule) string {
		srcs := r.AttrStrings("srcs")
		if len(srcs) != 1 || common.Commented(args.File, r) || !common.AllMatch(entries.EditedAttrs(r), func(attr string) bool { return attr == depGroupAttr }) {
			return ""
		}
		if name, err := sourceTargetName(srcs[0]); err != nil || name != r.Name() {
			return ""
		}
		return srcs[0]
	}
}

// Why: libraries generated per file before the folder had an __init__.py keep its old import root.
func supersededByPackage(args language.GenerateArgs) func(*rule.Rule) bool {
	none := func(*rule.Rule) bool { return false }
	if args.File == nil {
		return none
	}
	generatedFor := generatedSource(args)
	perFile := func(r *rule.Rule) bool {
		return r.Kind() == libraryKind && slices.Equal(r.AttrStrings("imports"), importsFor(0)) && generatedFor(r) != ""
	}
	packaged := slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		return isPythonKind(r.Kind()) && slices.Contains(common.LocalSources(args.File, r, "srcs"), "__init__.py")
	})
	if packaged || !slices.ContainsFunc(args.File.Rules, perFile) || !inPythonPackage(args.Config, args.Rel) {
		return none
	}
	return perFile
}

func misnamedIn(dir, src, file string) bool {
	content, err := common.ReadSource(filepath.Join(dir, src))
	return err == nil && misnamedTest(file, ParseModule(content))
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(packageRoots)
}
