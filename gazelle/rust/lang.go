package rust

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var cargoManifestFile = common.ManifestName("cargo")

const (
	languageName  = common.RustLanguage
	libraryKind   = "rust_library"
	binaryKind    = "rust_binary"
	testKind      = "rust_test"
	benchmarkKind = "rust_bench"
	procMacroKind = "rust_proc_macro"
	sharedKind    = "rust_shared_library"
	staticKind    = "rust_static_library"
	scriptKind    = "rust_build_script"

	upstreamScriptKind = "cargo_build_script"
)

var rustKinds = map[string]rule.KindInfo{
	libraryKind:   kindInfo(),
	binaryKind:    kindInfo(),
	testKind:      kindInfo(),
	benchmarkKind: kindInfo(),
	procMacroKind: kindInfo(),
	sharedKind:    kindInfo(),
	staticKind:    kindInfo(),
	scriptKind:    kindInfo(),
}

func isLibraryKind(kind string) bool {
	switch kind {
	case libraryKind, procMacroKind, sharedKind, staticKind:
		return true
	}
	return false
}

var registeredKinds = func() map[string]rule.KindInfo {
	kinds := maps.Clone(rustKinds)
	kinds[moduleSrcsKind] = rule.KindInfo{}
	return kinds
}()

func kindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs: []string{"crate_root"},
		NonEmptyAttrs: map[string]bool{
			"crate": true,
			"srcs":  true,
		},
		SubstituteAttrs: map[string]bool{"crate": true},
		MergeableAttrs: map[string]bool{
			"aliases":         true,
			cargoBinariesAttr: true,
			"coverage_lib":    true,
			"crate":           true,
			"crate_name":      true,
			"crate_root":      true,
			"srcs":            true,
		},
		ResolveAttrs: map[string]bool{"aliases": true, cargoBinariesAttr: true, "deps": true},
	}
}

type rustLang struct {
	language.BaseLang
	devVariants    map[label.Label]string
	errors         []common.GenerationError
	generating     common.PackageRef
	ignores        []*common.IgnoreEntry
	generated      common.GeneratedRels
	workspaceRoots map[string]*cargoManifest
	cargoLocks     map[string]*cargoLock
	written        *common.SingleLang
	macroLibraries map[label.Label]macroLibrary
	programs       map[string]map[string]string
	programUsers   map[string][]programUser
}

type rustConfig struct {
	common.IgnoreConfig
	moduleSrcs bool
	cratesHub  string
	mapped     map[label.Label][]string
}

type targetImports struct {
	production    []string
	test          []string
	mirrorPaths   []string
	mirrorDirs    map[string]string
	pathRefs      []string
	pathRefsTest  []string
	macroRefs     []string
	shadowedRefs  []string
	shadowedTest  []string
	libraryRefs   []string
	libraryUses   []string
	siblingLib    string
	scriptDep     string
	renames       map[string]string
	gated         map[string]bool
	gateTarget    map[string]string
	deferred      map[string]bool
	libNames      map[string]bool
	crateLabels   map[string]string
	cargoDeps     cargoDeps
	inheritedDeps []string
	writtenDeps   []string
	writtenNames  map[string]string
	listed        []string
	fixedDeps     []string
	testedDeps    []string
	testedFixed   []string
	droppedDeps   []string
	staleDeps     []string
	macroDeps     []string
	resolveFollow func(*targetImports)
	noManifest    bool
	declared      map[string]bool
}

func NewLanguage() language.Language { return &rustLang{} }

func (l *rustLang) Before(context.Context) {
	l.errors = nil
	l.ignores = nil
	l.generated.Reset()
	common.Errors.Reset()
	l.workspaceRoots = nil
	l.cargoLocks = nil
	l.written = nil
	l.macroLibraries = nil
}

func (*rustLang) DoneGeneratingRules() {}

func (l *rustLang) RegisterFlags(*flag.FlagSet, string, *config.Config) {}

func (l *rustLang) CheckFlags(fs *flag.FlagSet, c *config.Config) error {
	l.generated.ReadFlags(fs)
	common.CacheDirs(c)
	return nil
}

func (*rustLang) KnownDirectives() []string {
	return []string{"dx_ignore_import", moduleSrcsDirective, cratesHubDirective}
}

func (l *rustLang) Configure(c *config.Config, rel string, file *rule.File) {
	common.ConfigureExcludes(c, rel, file)
	common.ConfigureBuildGraph(c, rel, file)
	moduleSrcs := false
	cratesHub := ""
	mapped := make(map[label.Label][]string)
	if raw, ok := c.Exts[languageName]; ok {
		parent := common.MustAs[*rustConfig](raw)
		moduleSrcs = parent.moduleSrcs
		cratesHub = parent.cratesHub
		maps.Copy(mapped, parent.mapped)
	}
	if file != nil {
		for _, directive := range file.Directives {
			if name, dep, ok := resolvedCrate(directive); ok {
				target := crateTarget(label.New("", rel, ""), dep)
				if directive.Key == "resolve_regexp" {
					crate := crateOf(target)
					if matches, err := regexp.MatchString(name, crate); err == nil && matches {
						name = crate
					} else {
						name = ""
					}
				}
				mapped[target] = append(slices.Clip(mapped[target]), name)
				continue
			}
			if directive.Key == cratesHubDirective {
				if !validCratesHub(directive.Value) {
					l.fail(common.InPackage(rel), "rust: malformed # gazelle:%s %q: want a repository name such as crates", cratesHubDirective, directive.Value)
					continue
				}
				cratesHub = directive.Value
				continue
			}
			if directive.Key == moduleSrcsDirective {
				enabled, err := common.ParseBoolDirective(directive.Value)
				if err != nil {
					l.fail(common.InPackage(rel), "rust: malformed # gazelle:%s: %v", directive.Key, err)
					continue
				}
				moduleSrcs = enabled
			}
		}
	}
	declared, errs := common.DeclaredIgnores(languageName, rel, file)
	for _, msg := range errs {
		l.fail(common.InPackage(rel), "%s", msg)
	}
	l.ignores = append(l.ignores, declared...)
	inherited := common.MergeIgnores(common.InheritedIgnores(c, languageName), declared)
	c.Exts[languageName] = &rustConfig{Ignores: inherited, moduleSrcs: moduleSrcs, cratesHub: cratesHub, mapped: mapped}
}

func resolvedCrate(directive rule.Directive) (name, dep string, ok bool) {
	fields := strings.Fields(directive.Value)
	if directive.Key != "resolve" && directive.Key != "resolve_regexp" || len(fields) < 3 || fields[0] != languageName {
		return "", "", false
	}
	return fields[len(fields)-2], fields[len(fields)-1], true
}

func moduleSrcsEnabled(c *config.Config) bool {
	cfg, ok := c.Exts[languageName].(*rustConfig)
	return ok && cfg.moduleSrcs
}

func cratesHub(c *config.Config) string {
	if c == nil || c.Exts == nil {
		return ""
	}
	if cfg, ok := c.Exts[languageName].(*rustConfig); ok {
		return cfg.cratesHub
	}
	return ""
}

func (l *rustLang) fail(pkg common.PackageRef, format string, args ...any) {
	l.errors = append(l.errors, common.GenerationError{Language: languageName, Package: pkg, Generating: l.generating, Message: fmt.Sprintf(format, args...)})
}

func (l *rustLang) AfterResolvingDeps(ctx context.Context) {
	l.errors = append(l.errors, common.StaleIgnores(languageName, l.ignores, l.generated)...)
	common.Errors.Add(l.errors...)
	l.adopter().AfterResolvingDeps(ctx)
}

func (*rustLang) Name() string { return languageName }

func (*rustLang) Kinds() map[string]rule.KindInfo { return registeredKinds }

func (*rustLang) Loads() []rule.LoadInfo {
	return rustLoads("rules_dx")
}

func (l *rustLang) ApparentLoads(moduleToApparentName func(string) string) []rule.LoadInfo {
	repoName := moduleToApparentName("rules_dx")
	if repoName == "" {
		repoName = "rules_dx"
	}
	return rustLoads(repoName)
}

func rustLoads(rulesRepo string) []rule.LoadInfo {
	return []rule.LoadInfo{
		{Name: "@" + rulesRepo + "//rust:defs.bzl", Symbols: []string{binaryKind, libraryKind, testKind, benchmarkKind, procMacroKind, sharedKind, staticKind}},
		{Name: "@" + rulesRepo + "//rust:defs.bzl", Symbols: []string{scriptKind}},
		moduleSrcsLoads(),
	}
}

func (l *rustLang) Imports(c *config.Config, r *rule.Rule, file *rule.File) []resolve.ImportSpec {
	common.InsertNewFileLoads(file, r)
	if r.Kind() == sharedKind && file != nil {
		return []resolve.ImportSpec{{Lang: languageName, Imp: common.SharedLibrarySpec(file.Pkg)}}
	}
	if r.Kind() != libraryKind && r.Kind() != procMacroKind || isDevVariant(r) {
		return nil
	}
	if r.Kind() == libraryKind {
		l.recordMacros(c, r, file)
	}
	return l.adopter().Indexed(r, file, []resolve.ImportSpec{{Lang: languageName, Imp: effectiveCrateName(r)}})
}

var crateNameEscaper = strings.NewReplacer("-", "_", "/", "_")

func effectiveCrateName(r *rule.Rule) string {
	if name := r.AttrString("crate_name"); name != "" {
		return name
	}
	return crateNameEscaper.Replace(r.Name())
}

func effectiveCrateRoot(r *rule.Rule) string {
	if root := r.AttrString("crate_root"); root != "" {
		return root
	}
	if r.Attr("crate") != nil {
		return ""
	}
	srcs := plainStrings(r.Attr("srcs"))
	if len(srcs) == 1 {
		return srcs[0]
	}
	defaultRoot := "lib.rs"
	if r.Kind() == binaryKind || r.Kind() == benchmarkKind || r.Kind() == scriptKind {
		defaultRoot = "main.rs"
	} else if r.Kind() == testKind {
		if harness, ok := r.Attr("use_libtest_harness").(*bzl.Ident); ok && harness.Name == "False" {
			defaultRoot = "main.rs"
		}
	}
	for _, base := range []string{defaultRoot, effectiveCrateName(r) + ".rs"} {
		shortest := ""
		for _, src := range srcs {
			if path.Base(src) == base && (shortest == "" || len(src) < len(shortest)) {
				shortest = src
			}
		}
		if shortest != "" {
			return shortest
		}
	}
	return ""
}

func (*rustLang) Embeds(*rule.Rule, label.Label) []label.Label { return nil }

func (l *rustLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	l.generated.Add(args.Rel)
	l.generating = common.InPackage(args.Rel)
	defer func() { l.generating = common.UnknownPackage }()
	defer common.OriginalKinds(args, l.Kinds())()
	failures := len(l.errors)
	result := l.generateRules(args)
	if len(l.errors) == failures {
		result.Empty = append(result.Empty, staleDevVariants(args.File, result.Gen)...)
	}
	if err := setTestData(args, result.Gen); err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: list test data: %v", args.Rel, err)
	}
	if args.File == nil && (len(result.Gen) > 0 || len(l.errors) > failures) {
		if owner, ok := common.AncestorOwner(args.Config, args.Rel); ok {
			common.NoticeAncestorOwned(args.Rel, owner)
			l.errors = l.errors[:failures]
			return language.GenerateResult{}
		}
	}
	omitDefaults(args.File, result.Gen)
	l.requireWrittenTestsDirs(args)
	if len(l.errors) > failures {
		return result
	}
	result = common.WithoutMacroNames(args, languageName, common.WithoutBuiltByMacro(args, rustKinds, result))
	common.ResolveFirst(args, rustKinds, result, l.Resolve)
	return l.adoptWritten(args, result)
}

func omitDefaults(file *rule.File, gen []*rule.Rule) {
	for _, r := range gen {
		var prior *rule.Rule
		if file != nil {
			prior = matchingRule(file.Rules, r)
		}
		omitDefault(prior, r, "crate_name", effectiveCrateName)
		if prior == nil || listsOnlySources(prior) {
			omitDefault(prior, r, "crate_root", conventionalCrateRoot)
		}
	}
}

func omitDefault(prior, r *rule.Rule, attr string, effective func(*rule.Rule) string) {
	value := r.Attr(attr)
	if value == nil || prior != nil && prior.Attr(attr) != nil {
		return
	}
	written := r.AttrString(attr)
	r.DelAttr(attr)
	if effective(r) != written {
		r.SetAttr(attr, value)
	}
}

func conventionalCrateRoot(r *rule.Rule) string {
	root := effectiveCrateRoot(r)
	if len(plainStrings(r.Attr("srcs"))) == 1 || path.Base(root) == "lib.rs" {
		return root
	}
	return ""
}

func listsOnlySources(r *rule.Rule) bool {
	srcs := r.Attr("srcs")
	if srcs == nil {
		return true
	}
	list, ok := srcs.(*bzl.ListExpr)
	return ok && !keptAttr(r, "srcs") && !slices.ContainsFunc(list.List, func(item bzl.Expr) bool {
		_, literal := item.(*bzl.StringExpr)
		return !literal || rule.ShouldKeep(item)
	})
}

func (l *rustLang) generateRules(args language.GenerateArgs) language.GenerateResult {
	cargo := hasCargoManifest(args)
	if !cargo && args.File == nil && ownedByAncestorCrate(args.Config, args.Rel) {
		return l.finish(args, nil, crateDefaults{edition: rulesDxEdition}, language.GenerateResult{})
	}
	walked, err := sourceFiles(args.Config, args.Rel, func(match func(src string) bool) bool { return common.Lists(args.File, rustKinds, match) })
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	files := withoutExcluded(walked, args)
	if cargo {
		return l.generateCargo(args, walked, files)
	}
	if len(files) == 0 {
		return l.finish(args, walked, crateDefaults{edition: rulesDxEdition}, language.GenerateResult{})
	}

	excluded := func(name string) bool { return common.Excluded(args.Config, name) }
	visible := slices.DeleteFunc(slices.Clone(files), excluded)
	roots := DiscoverCrateRoots(args.Rel, visible)
	packageTests, err := discoverPackageTests(args, visible)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	if args.Rel == "" && args.Config != nil {
		roots.RootName = args.Config.RepoName
	}
	if !roots.HasRoots() && len(packageTests) == 0 {
		return l.finish(args, walked, crateDefaults{edition: rulesDxEdition}, language.GenerateResult{})
	}
	read := func(name string) ([]byte, error) {
		return os.ReadFile(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(name)))
	}
	existsSet := setOf(files)
	exists := func(name string) bool { return existsSet[name] }
	sources := newCrateSources(read)
	crateRoots := roots.all()
	for _, test := range packageTests {
		crateRoots = append(crateRoots, test.Root)
	}
	sources.parseAhead(crateRoots, exists)

	trees := make(map[string]map[string]*FileFacts)
	owners := make(map[string]sourceOwner)
	for _, root := range roots.all() {
		tree, loadErr := sources.load(root, exists)
		if loadErr != nil {
			l.fail(common.InPackage(args.Rel), "%v", loadErr)
			return language.GenerateResult{}
		}
		trees[root] = tree
		if claimErr := claimSources(owners, root, root != roots.LibRoot, tree); claimErr != nil {
			l.fail(common.InPackage(args.Rel), "%v", claimErr)
			return language.GenerateResult{}
		}
	}
	for _, test := range packageTests {
		if trees[test.Root], err = sources.load(test.Root, exists); err != nil {
			l.fail(common.InPackage(args.Rel), "%v", err)
			return language.GenerateResult{}
		}
	}
	shape, err := ShapeCrate(roots)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}

	var result language.GenerateResult
	if shape.LibTarget != "" {
		tree := trees[roots.LibRoot]
		kind := writtenLibraryKind(args, roots.LibRoot)
		split := hasTestOnly(tree)
		r := crateRule(kind, shape.LibTarget, shape.Name, roots.LibRoot, tree, args.Rel, split)
		setInitialAttrs(args, r, crateDefaults{edition: rulesDxEdition})
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, importsFor(tree))
		if needsUnitTest(args, r, tree) {
			result.Gen = append(result.Gen, unitTestRule(common.UnitTestName(shape.LibTarget), shape.LibTarget, shape.Name, roots.LibRoot, tree, args.Rel, split))
			result.Imports = append(result.Imports, sourceOnlyTestImports(tree, split))
		}
	}
	for _, bin := range shape.Binaries {
		tree := trees[bin.Root]
		split := hasTestOnly(tree)
		gen := []*rule.Rule{crateRule(binaryKind, bin.Name, bin.Crate, bin.Root, tree, args.Rel, split)}
		result.Imports = append(result.Imports, importsFor(tree))
		if needsUnitTest(args, gen[0], tree) {
			gen = append(gen, unitTestRule(bin.Test, bin.Name, bin.Crate, bin.Root, tree, args.Rel, split))
			result.Imports = append(result.Imports, sourceOnlyTestImports(tree, split))
		}
		gen[0].SetPrivateAttr(derivedNameAttr, true)
		result.Gen = append(result.Gen, gen...)
	}
	for _, test := range append(shape.Tests, packageTests...) {
		if !mayHoldTests(trees[test.Root]) || rootsTestLibrary(args, relativeTo(args.Rel, test.Root)) {
			continue
		}
		l.requireTestsDir(args, test.Root)
		r := crateRule(testKind, test.Name, strings.TrimSuffix(path.Base(test.Root), ".rs"), test.Root, trees[test.Root], args.Rel, false)
		r.SetPrivateAttr(usedBinariesAttr, binariesUsedIn(trees[test.Root]))
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, importsFor(trees[test.Root]))
	}
	return l.finishCrates(args, walked, crateDefaults{edition: rulesDxEdition}, result, otherLibraries(args.Rel, roots.LibRoot, result.Gen))
}

func otherLibraries(pkg, root string, gen []*rule.Rule) []leftOutCrate {
	if root == "" {
		return nil
	}
	kinds := make(map[string]rule.KindInfo)
	for kind, info := range rustKinds {
		generated := slices.ContainsFunc(gen, func(r *rule.Rule) bool { return r.Kind() == kind })
		if isLibraryKind(kind) && !generated {
			kinds[kind] = info
		}
	}
	return []leftOutCrate{{root: packageRelative(pkg, root), kinds: kinds}}
}

func writtenLibraryKind(args language.GenerateArgs, root string) string {
	if args.File == nil {
		return libraryKind
	}
	kind := libraryKind
	for _, r := range args.File.Rules {
		if !isLibraryKind(r.Kind()) || !hasCrateRoot(args.Rel, r, packageRelative(args.Rel, root)) {
			continue
		}
		if r.Kind() == libraryKind {
			return libraryKind
		}
		if kind == libraryKind {
			kind = r.Kind()
		}
	}
	return kind
}

func hasCargoManifest(args language.GenerateArgs) bool {
	return slices.Contains(args.RegularFiles, cargoManifestFile)
}

func sourceOnlyTestImports(tree map[string]*FileFacts, selfContained bool) targetImports {
	imports := importsFor(tree)
	if selfContained {
		return imports
	}
	return targetImports{test: imports.test, pathRefsTest: imports.pathRefsTest, shadowedRefs: imports.shadowedRefs, shadowedTest: imports.shadowedTest, libraryRefs: imports.pathRefs, libraryUses: imports.production, declared: imports.declared}
}

func (l *rustLang) finish(args language.GenerateArgs, walked []string, defaults crateDefaults, result language.GenerateResult) language.GenerateResult {
	return l.finishCrates(args, walked, defaults, result, nil)
}

func (l *rustLang) finishCrates(args language.GenerateArgs, walked []string, defaults crateDefaults, result language.GenerateResult, leftOut []leftOutCrate) language.GenerateResult {
	result, elsewhere := l.withoutPlaced(args, result)
	result = holdersFirst(args.File, result)
	names := adoptExistingNames(args, defaults, result.Gen)
	result = withoutCovered(args, names, result)
	for _, r := range result.Gen {
		if tie, tied := names.ties[unitTestOf(r)]; tied && !names.adopted[r] {
			l.fail(common.InPackage(args.Rel), "rust: %s: %s: %v", args.Rel, r.Name(), tie.err)
			return language.GenerateResult{}
		}
	}
	crates, err := l.packageCrates(args)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	names.crates, names.leftOut = crates, leftOut
	separateTestNames(args, walked, defaults, names, result.Gen)
	if !hasCargoManifest(args) {
		adoptExistingCrateNames(args.File, result.Gen)
	}
	restoreManifestDirs := withoutManifestDirs(args, result.Gen)
	inherited, err := inheritCrateAttrs(args.File, result.Gen, defaults.devOnlyFeatures())
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	defaults.setTestFeatures(args.File, result.Gen)
	defaults.setTestDescription(result.Gen)
	restoreManifestDirs()
	if setErr := setIncludes(args, result.Gen); setErr != nil {
		l.fail(common.InPackage(args.Rel), "%v", setErr)
		return language.GenerateResult{}
	}
	gone := gonePackages(args.Config, args.Rel)
	unoffered := func(string) bool { return false }
	if args.Config.RepoRoot != "" {
		unoffered = l.staleCrates(args.Config, args.Rel)
	}
	stale := gone
	if !hasCargoManifest(args) {
		stale = func(dep string) bool { return gone(dep) || unoffered(dep) }
	}
	succeeds := l.successors(args.Config, args.File, label.New("", args.Rel, ""))
	for i, raw := range result.Imports {
		current, ok := raw.(targetImports)
		if !ok {
			continue
		}
		for _, dep := range []*string{&current.siblingLib, &current.scriptDep} {
			if to, toOK := names.renamed[*dep]; toOK {
				*dep = to
			}
			if tie, tied := names.ties[*dep]; tied {
				listed := tie.listedBy(args, result.Gen[i])
				if listed == "" {
					l.fail(common.InPackage(args.Rel), "rust: %s: %s: %v", args.Rel, result.Gen[i].Name(), tie.err)
					return language.GenerateResult{}
				}
				*dep = listed
			}
			if crate, placed := elsewhere[*dep]; placed {
				if crate.err != nil {
					l.fail(common.InPackage(args.Rel), "rust: %s: %s: %v", args.Rel, result.Gen[i].Name(), crate.err)
					return language.GenerateResult{}
				}
				*dep = crate.name
			}
		}
		current.cargoDeps.file = args.File
		current.noManifest = !hasCargoManifest(args)
		if args.File != nil {
			var fixed []string
			if old := matchingRule(args.File.Rules, result.Gen[i]); old != nil {
				current.writtenNames = aliasedDeps(old.Attr("aliases"))
				hand := splitDeps(args.File, old.Attr("deps"))
				current.cargoDeps.computed = len(hand.rest) > 0
				current.fixedDeps = hand.fixedLabels(args.File)
				fixed = slices.Clone(current.fixedDeps)
				for _, item := range hand.items {
					kept := keptAttr(old, "deps") || rule.ShouldKeep(item)
					dropped := !current.noManifest && unoffered(item.Value) && !current.cargoDeps.owned.owns(item.Value)
					if !kept && (dropped || stale(item.Value)) {
						current.staleDeps = append(current.staleDeps, item.Value)
						if dropped || gone(item.Value) {
							current.cargoDeps.replaced = append(current.cargoDeps.replaced, item.Value)
						}
						continue
					}
					if kept {
						fixed = append(fixed, item.Value)
					} else {
						current.listed = append(current.listed, item.Value)
					}
					if current.noManifest && !kept {
						current.writtenDeps = append(current.writtenDeps, item.Value)
						if script := buildScriptNamed(args.File, item.Value); script != "" {
							current.scriptDep = script
						}
					}
				}
				if current.noManifest {
					current.libNames = cratesOfCalls(hand.unread)
					macros, _ := common.ReadItems(args.File, old.Attr("proc_macro_deps"))
					for _, macro := range macros {
						current.macroDeps = append(current.macroDeps, macro.Value)
					}
				}
			}
			current.listed = slices.Concat(fixed[len(current.fixedDeps):], current.listed)
			if library := testedBy(args.File, result.Gen, result.Gen[i], inherited[result.Gen[i]]); library != nil {
				current.resolveFollow = func(imports *targetImports) { imports.followLibrary(library, succeeds, stale, fixed) }
			}
		}
		result.Imports[i] = current
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	left := withoutStale(args, walked, defaults, names, result.Gen)
	l.setCoverageLib(args, left, result.Gen)
	result = yieldBinaries(args, left, result)
	l.setCargoBinaries(args, result.Gen)
	err = common.CheckClaims(left.File, args.OtherGen, generatedClaims(args.Rel, result.Gen))
	if err == nil {
		err = checkDerivedNames(args, result.Gen)
	}
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	return mergeStale(args, walked, defaults, names, result)
}

type placedCrate struct {
	name string
	err  error
}

func (l *rustLang) withoutPlaced(args language.GenerateArgs, result language.GenerateResult) (language.GenerateResult, map[string]placedCrate) {
	placed := make(map[string]placedCrate)
	kept := language.GenerateResult{Empty: result.Empty}
	owners := common.FileOwners(args, l.Kinds())
	for i, r := range result.Gen {
		root := r.AttrString("crate_root")
		_, subjectPlaced := placed[unitTestOf(r)]
		if !subjectPlaced && !ownedInLoop(args, r.Kind(), root) && (root == "" || slices.Contains(common.Placeable(args, l.Kinds(), []string{root}), root)) {
			kept.Gen = append(kept.Gen, r)
			kept.Imports = append(kept.Imports, result.Imports[i])
			continue
		}
		if subjectPlaced {
			continue
		}
		kinds := []string{r.Kind()}
		if isLibraryKind(r.Kind()) {
			kinds = []string{libraryKind, procMacroKind}
		}
		name, err := owners.Dependency(root, r.Name(), kinds...)
		placed[r.Name()] = placedCrate{name, err}
		common.Placeable(args, l.Kinds(), plainStrings(r.Attr("srcs")))
	}
	return kept, placed
}

func ownedInLoop(args language.GenerateArgs, kind, root string) bool {
	owners := common.FileOwners(args, rustKinds)
	found := slices.Clone(owners.Of(root))
	for _, owner := range owners.Of(root) {
		found = append(found, owners.OfCrate(owner.Name)...)
	}
	return slices.ContainsFunc(found, func(owner common.Owner) bool {
		return owner.Ours() && owner.Kind == kind && !strings.HasSuffix(owner.Name, devVariantSuffix) &&
			common.ExistingRule(args.File, kind, owner.Name) == nil
	})
}

func withoutCovered(args language.GenerateArgs, names adoption, result language.GenerateResult) language.GenerateResult {
	owners := common.FileOwners(args, rustKinds)
	subjects := testSubjects(result.Gen)
	covered := make(map[*rule.Rule]bool)
	kept := language.GenerateResult{Empty: result.Empty}
	for i, r := range result.Gen {
		root, subject := r.AttrString("crate_root"), subjects[r]
		var found []common.Owner
		if subject != nil {
			root = subject.AttrString("crate_root")
			found = owners.OfCrate(subject.Name())
		}
		found = slices.Concat(found, owners.Of(root))
		covered[r] = covered[subject] || !names.adopted[r] && !isLibraryKind(r.Kind()) &&
			slices.ContainsFunc(found, func(owner common.Owner) bool { return owner.Covers(r.Kind(), r.Name()) })
		if !covered[r] {
			kept.Gen = append(kept.Gen, r)
			kept.Imports = append(kept.Imports, result.Imports[i])
		}
	}
	return kept
}

func holdersFirst(file *rule.File, result language.GenerateResult) language.GenerateResult {
	subjects := testSubjects(result.Gen)
	holds := func(r *rule.Rule) bool {
		existing := common.ExistingRule(file, r.Kind(), r.Name())
		return r.Kind() == binaryKind && existing != nil && hasCrateRoot(file.Pkg, existing, r.AttrString("crate_root"))
	}
	ordered := language.GenerateResult{Empty: result.Empty}
	for _, first := range []bool{true, false} {
		for i, r := range result.Gen {
			subject := r
			if of := subjects[r]; of != nil {
				subject = of
			}
			if holds(subject) == first {
				ordered.Gen = append(ordered.Gen, r)
				ordered.Imports = append(ordered.Imports, result.Imports[i])
			}
		}
	}
	return ordered
}

func testSubjects(gen []*rule.Rule) map[*rule.Rule]*rule.Rule {
	subjects := make(map[*rule.Rule]*rule.Rule)
	named := make(map[string]*rule.Rule, len(gen))
	for _, r := range gen {
		if r.Kind() != testKind {
			named[r.Name()] = r
		} else if subject := named[unitTestOf(r)]; subject != nil {
			subjects[r] = subject
		}
	}
	return subjects
}

func (l *rustLang) setCoverageLib(args, left language.GenerateArgs, gen []*rule.Rule) {
	_, mapped := args.Config.KindMap[testKind]
	mayExist := common.MayBeOutput(left, l.Kinds())
	libs, made := make(map[string]bool), make(map[string]bool)
	for _, r := range gen {
		made[r.Name()] = true
		if isLibraryKind(r.Kind()) {
			libs[r.Name()] = true
		}
	}
	for _, r := range gen {
		if of := unitTestOf(r); of != "" && r.Attr("crate") == nil && libs[of] {
			r.SetAttr("coverage_lib", ":"+of)
		}
		if !mapped || args.File == nil || r.Kind() != testKind {
			continue
		}
		old := matchingRule(args.File.Rules, r)
		if old == nil || old.Attr("coverage_lib") == nil {
			continue
		}
		name, local := common.SiblingName(args.Config, args.Rel, old.AttrString("coverage_lib"))
		if !local || name == "" || made[name] || mayExist(name) {
			r.SetAttr("coverage_lib", old.Attr("coverage_lib"))
		}
	}
}

type cargoPrograms map[string]string

func (p cargoPrograms) BzlExpr() bzl.Expr { return rule.ExprFromValue(map[string]string(p)) }

func (p cargoPrograms) Merge(bzl.Expr) bzl.Expr { return p.BzlExpr() }

type testedPrograms struct {
	pkg   string
	use   binaryUse
	local cargoPrograms
}

type programUser struct {
	dir string
	use binaryUse
}

func (u binaryUse) programs(built map[string]string, pkg string) cargoPrograms {
	used := make(cargoPrograms)
	for cargoName, name := range built {
		if u.computed || slices.Contains(u.names, cargoName) {
			used[cargoName] = label.New("", pkg, name).String()
		}
	}
	return used
}

func (l *rustLang) setCargoBinaries(args language.GenerateArgs, gen []*rule.Rule) {
	built := make(map[string]string)
	for _, r := range gen {
		if name := common.As[string](r.PrivateAttr(cargoNameAttr)); name != "" {
			built[name] = r.Name()
		}
	}
	if l.programs == nil {
		l.programs, l.programUsers = make(map[string]map[string]string), make(map[string][]programUser)
	}
	l.programs[args.Rel] = built
	l.showPrograms(args, gen, built)
	pkg, manifest := l.testedPackage(args)
	for _, r := range gen {
		used := make(cargoPrograms)
		if args.File != nil && !hasCargoManifest(args) {
			if old := matchingRule(args.File.Rules, r); old != nil {
				used = stringDict(old.Attr(cargoBinariesAttr))
			}
		}
		use := common.As[binaryUse](r.PrivateAttr(usedBinariesAttr))
		for name := range use.programs(built, args.Rel) {
			used[name] = ":" + built[name]
		}
		if len(used) > 0 {
			r.SetAttr(cargoBinariesAttr, used)
		}
		if manifest != nil && (use.computed || use.packageName || len(use.names) > 0) {
			if use.packageName {
				use.names = append(use.names, manifest.packageName)
				setRustcEnv(r, packageNameEnv, manifest.packageName)
			}
			r.SetPrivateAttr(testedPackageAttr, testedPrograms{pkg, use, used})
			l.programUsers[pkg] = append(l.programUsers[pkg], programUser{args.Rel, use})
		}
	}
}

func (l *rustLang) testedPackage(args language.GenerateArgs) (string, *cargoManifest) {
	if hasCargoManifest(args) || path.Base(args.Rel) != "tests" {
		return "", nil
	}
	pkg := strings.TrimSuffix(strings.TrimSuffix(args.Rel, "tests"), "/")
	manifest, err := l.cargoManifestAt(args.Config.RepoRoot, pkg)
	if err != nil || manifest == nil || manifest.virtual {
		return "", nil
	}
	return pkg, manifest
}

func (l *rustLang) showPrograms(args language.GenerateArgs, gen []*rule.Rule, built map[string]string) {
	if !common.ShouldSetVisibility(args) {
		return
	}
	for _, r := range gen {
		var visibility []string
		for _, user := range l.programUsers[args.Rel] {
			if _, used := user.use.programs(built, args.Rel)[common.As[string](r.PrivateAttr(cargoNameAttr))]; used {
				visibility = append(visibility, "//"+user.dir+":__pkg__")
			}
		}
		if len(visibility) > 0 {
			slices.Sort(visibility)
			r.SetAttr("visibility", slices.Compact(visibility))
		}
	}
}

func (l *rustLang) resolvePrograms(r *rule.Rule) {
	tested, ok := r.PrivateAttr(testedPackageAttr).(testedPrograms)
	if !ok {
		return
	}
	used := make(cargoPrograms)
	maps.Copy(used, tested.local)
	maps.Copy(used, tested.use.programs(l.programs[tested.pkg], tested.pkg))
	if len(used) > 0 {
		r.SetAttr(cargoBinariesAttr, used)
	}
}

func buildScriptNamed(file *rule.File, dep string) string {
	from := label.New("", file.Pkg, "")
	for _, r := range file.Rules {
		if (r.Kind() == scriptKind || r.Kind() == upstreamScriptKind) && common.CanonicalLabel(from, dep) == common.CanonicalLabel(from, ":"+r.Name()) {
			return r.Name()
		}
	}
	return ""
}

func hasCrateRoot(pkg string, r *rule.Rule, root string) bool {
	name, _ := common.LocalSource(pkg, effectiveCrateRoot(r))
	return root != "" && name == root
}

func mayRootCrate(file *rule.File, r *rule.Rule, root string) bool {
	return r.Attr("crate") == nil && r.Attr("crate_root") == nil && common.HasComputedSources(r) &&
		slices.Contains(common.ExprSources(file, r.Attr("srcs")), root)
}

type adoption struct {
	renamed map[string]string
	adopted map[*rule.Rule]bool
	rivals  map[*rule.Rule]bool
	ties    map[string]tie
	crates  []string
	leftOut []leftOutCrate
}

type tie struct {
	rivals []*rule.Rule
	err    error
}

func (t tie) listedBy(args language.GenerateArgs, r *rule.Rule) string {
	existing := common.ExistingRule(args.File, r.Kind(), r.Name())
	if existing == nil {
		return ""
	}
	deps := common.LocalSources(args.File, existing, "deps")
	for _, rival := range t.rivals {
		if slices.Contains(deps, rival.Name()) {
			return rival.Name()
		}
	}
	return ""
}

func (a adoption) addRivals(file *rule.File, kind, conventional string, owners []common.Owner, match func(*rule.Rule) bool) []*rule.Rule {
	var rivals []*rule.Rule
	for _, owner := range owners {
		if !owner.Ours() || owner.Kind != kind {
			continue
		}
		if existing := common.ExistingRule(file, kind, owner.Name); existing != nil && match(existing) && !slices.Contains(rivals, existing) {
			rivals = append(rivals, existing)
		}
	}
	if len(rivals) < 2 || slices.ContainsFunc(rivals, func(rival *rule.Rule) bool { return rival.Name() == conventional }) {
		return nil
	}
	for _, rival := range rivals {
		a.rivals[rival] = true
	}
	return rivals
}

func adoptExistingNames(args language.GenerateArgs, defaults crateDefaults, gen []*rule.Rule) adoption {
	result := adoption{renamed: make(map[string]string), adopted: make(map[*rule.Rule]bool), rivals: make(map[*rule.Rule]bool), ties: make(map[string]tie)}
	file := args.File
	if file == nil {
		return result
	}
	owners := common.FileOwners(args, rustKinds)
	subjects := testSubjects(gen)
	taken := make(map[string]bool, len(gen))
	generated := make(map[*rule.Rule]string, len(gen))
	for _, r := range gen {
		generated[r] = r.Name()
		if r.Kind() != testKind {
			taken[r.Name()] = true
		}
	}
	for _, r := range gen {
		name := common.BinaryName(r.Name())
		if r.Kind() == binaryKind && !taken[name] && slices.ContainsFunc(file.Rules, func(existing *rule.Rule) bool {
			return existing.Name() == r.Name() && isLibraryKind(existing.Kind())
		}) {
			delete(taken, r.Name())
			taken[name] = true
			r.SetName(name)
			r.SetPrivateAttr(derivedNameAttr, true)
		}
	}
	owned := make(map[*rule.Rule]bool)
	adopt := func(r *rule.Rule, match func(*rule.Rule) bool) bool {
		found := closestRule(args, defaults, r, func(existing *rule.Rule) bool {
			return match(existing) && !owned[existing] && (existing.Name() == r.Name() || !taken[existing.Name()])
		})
		if found == nil {
			return false
		}
		if r.Kind() != testKind {
			delete(taken, r.Name())
		}
		taken[found.Name()] = true
		owned[found] = true
		result.adopted[r] = true
		r.SetName(found.Name())
		return true
	}
	for _, r := range gen {
		if r.Kind() == testKind {
			continue
		}
		root := r.AttrString("crate_root")
		byRoot := func(existing *rule.Rule) bool { return hasCrateRoot(file.Pkg, existing, root) }
		tested := func(existing *rule.Rule) bool {
			return byRoot(existing) && slices.ContainsFunc(owners.OfCrate(existing.Name()), func(owner common.Owner) bool { return owner.Ours() && owner.Kind == testKind })
		}
		rivals := result.addRivals(file, r.Kind(), r.Name(), owners.Of(root), byRoot)
		_, err := owners.Choose([]string{root}, r.Kind(), r.Name())
		tied := len(rivals) > 0 && err != nil
		if !tied || !adopt(r, tested) {
			adopt(r, byRoot)
		}
		if tied {
			result.ties[r.Name()] = tie{rivals, err}
		}
		if old := generated[r]; r.Name() != old {
			result.renamed[old] = r.Name()
		}
	}
	testRivals := make(map[*rule.Rule][]*rule.Rule)
	for _, r := range gen {
		if r.Kind() != testKind {
			continue
		}
		of, crate := unitTestOf(r), subjects[r]
		if crate != nil && crate.Name() != of {
			of = crate.Name()
			r.SetPrivateAttr(unitTestOfAttr, of)
			if r.Attr("crate") != nil {
				r.SetAttr("crate", ":"+of)
			}
		}
		root := r.AttrString("crate_root")
		byRoot := func(existing *rule.Rule) bool { return hasCrateRoot(file.Pkg, existing, root) }
		byCrate := func(existing *rule.Rule) bool {
			return existing.AttrString("crate_root") == "" && common.IsSiblingLabel(args.Config, file.Pkg, existing.AttrString("crate"), of)
		}
		owner := root
		if crate != nil {
			owner = crate.AttrString("crate_root")
		}
		rivals := result.addRivals(file, testKind, r.Name(), slices.Concat(owners.Of(owner), owners.OfCrate(of)), func(existing *rule.Rule) bool {
			return byCrate(existing) || hasCrateRoot(file.Pkg, existing, owner)
		})
		if len(rivals) > 0 {
			testRivals[r] = rivals
		}
		if root != "" {
			if !adopt(r, byRoot) && (of == "" || !adopt(r, byCrate)) {
				adopt(r, func(existing *rule.Rule) bool {
					return existing.Name() == r.Name() && mayRootCrate(file, existing, root)
				})
			}
			continue
		}
		if crate == nil || adopt(r, byCrate) {
			continue
		}
		root = crate.AttrString("crate_root")
		names := map[string]bool{crate.AttrString("crate_name"): true}
		for _, existing := range file.Rules {
			if existing.Kind() == crate.Kind() && existing.Name() == crate.Name() {
				names[effectiveCrateName(existing)] = true
			}
		}
		adopt(r, func(existing *rule.Rule) bool {
			return existing.Attr("crate") == nil && byRoot(existing) && (existing.Name() == r.Name() || names[effectiveCrateName(existing)])
		})
	}
	for test, rivals := range testRivals {
		if !result.adopted[test] {
			for _, rival := range rivals {
				delete(result.rivals, rival)
			}
		}
	}
	return result
}

func adoptExistingCrateNames(file *rule.File, gen []*rule.Rule) {
	if file == nil {
		return
	}
	existing := make(map[string]*rule.Rule, len(file.Rules))
	for _, r := range file.Rules {
		existing[r.Kind()+":"+r.Name()] = r
	}
	byName := make(map[string]*rule.Rule, len(gen))
	for _, r := range gen {
		byName[r.Name()] = r
		if r.AttrString("crate_root") == "" || unitTestOf(r) != "" {
			continue
		}
		old := existing[r.Kind()+":"+r.Name()]
		if old == nil {
			continue
		}
		if name := old.Attr("crate_name"); name != nil {
			r.SetAttr("crate_name", name)
		} else {
			r.DelAttr("crate_name")
		}
	}
	for _, r := range gen {
		of := unitTestOf(r)
		if of == "" || r.AttrString("crate_root") == "" {
			continue
		}
		if crate := byName[of]; crate != nil {
			r.SetAttr("crate_name", effectiveCrateName(crate))
		}
	}
}

var crateInheritedAttrs = []string{"crate_features", "edition", "proc_macro_deps", "rustc_env", "rustc_env_files", "rustc_flags"}

// inheritCrateAttrs returns the existing rule of the crate that each self-contained unit test compiles.
func inheritCrateAttrs(file *rule.File, gen []*rule.Rule, devOnly []string) (map[*rule.Rule]*rule.Rule, error) {
	if file == nil {
		return nil, nil
	}
	crates := make(map[*rule.Rule]*rule.Rule)
	existing := make(map[string]*rule.Rule, len(file.Rules))
	for _, r := range file.Rules {
		existing[r.Name()] = r
	}
	for _, t := range gen {
		of := unitTestOf(t)
		if of == "" || t.AttrString("crate_root") == "" {
			continue
		}
		crate := existing[of]
		if crate == nil || (crate.Kind() != libraryKind && crate.Kind() != binaryKind) {
			continue
		}
		crates[t] = crate
		var old *rule.Rule
		if prev := existing[t.Name()]; prev != nil && prev.Kind() == testKind {
			old = prev
		}
		for _, attr := range crateInheritedAttrs {
			value := crate.Attr(attr)
			if value == nil || t.Attr(attr) != nil {
				continue
			}
			devFeatures := attr == "crate_features" && len(devOnly) > 0
			if devFeatures && (old == nil || old.Attr(attr) == nil) {
				continue
			}
			if devFeatures {
				want := slices.Concat(plainStrings(value), devOnly)
				slices.Sort(want)
				if slices.Equal(old.AttrStrings(attr), slices.Compact(want)) {
					continue
				}
			}
			if old != nil {
				if have := old.Attr(attr); have != nil {
					if bzl.FormatString(have) != bzl.FormatString(value) {
						return nil, unequalCrateAttr(file, t.Name(), of, attr, have, value)
					}
					continue
				}
			}
			t.SetAttr(attr, value)
		}
	}
	return crates, nil
}

func unequalCrateAttr(file *rule.File, test, crate, attr string, have, want bzl.Expr) error {
	return fmt.Errorf("rust: %s: unit test %s sets %s = %s but its crate %s sets %s; a self-contained unit test does not inherit it, so make them equal",
		file.Path, test, attr, bzl.FormatString(have), crate, bzl.FormatString(want))
}

func plainStrings(e bzl.Expr) []string {
	list, ok := e.(*bzl.ListExpr)
	if !ok {
		return nil
	}
	out := []string{}
	for _, item := range list.List {
		str, strOK := item.(*bzl.StringExpr)
		if !strOK {
			return nil
		}
		out = append(out, str.Value)
	}
	return out
}

func init() { common.RegisterLanguage(NewLanguage) }

const cratesHubDirective = "dx_rust_crates_hub"

func validCratesHub(repo string) bool {
	return repo != "" && !strings.ContainsAny(repo, "@/: \t")
}

func setOf(names []string) map[string]bool {
	set := make(map[string]bool, len(names))
	for _, name := range names {
		set[name] = true
	}
	return set
}

func withoutExcluded(files []string, args language.GenerateArgs) []string {
	subdirs := setOf(args.Subdirs)
	kept := files[:0:0]
	for _, name := range files {
		local := strings.TrimPrefix(strings.TrimPrefix(name, args.Rel), "/")
		first, _, nested := strings.Cut(local, "/")
		if nested && !subdirs[first] {
			continue
		}
		kept = append(kept, name)
	}
	return kept
}

func ownedByAncestorCrate(c *config.Config, rel string) bool {
	if c == nil {
		return false
	}
	for dir := range common.Parents(rel) {
		if common.IsFile(c, path.Join(dir, cargoManifestFile)) || inSourceOnlyCrate(c, dir, rel) {
			return true
		}
		if common.HasBuildFile(c, dir) {
			return false
		}
	}
	return false
}

func inSourceOnlyCrate(c *config.Config, dir, rel string) bool {
	if !common.IsFile(c, path.Join(dir, "src/lib.rs")) && !common.IsFile(c, path.Join(dir, "src/main.rs")) && !hasFoundBinary(c, dir) {
		return false
	}
	top, _, _ := strings.Cut(relativeTo(dir, rel), "/")
	refs := fileRefsIn(c, dir)
	return top == "src" || top == cargoRootDirs[testKind] || usedFromOutside(refs.modules, rel) || usedFromOutside(refs.includes, rel)
}

func hasFoundBinary(c *config.Config, dir string) bool {
	return common.Cached(c, "rust-found-binary", dir, func() bool {
		bins := path.Join(dir, cargoRootDirs[binaryKind])
		if !common.Exists(c, bins) || common.HasBuildFile(c, path.Dir(bins)) || common.HasBuildFile(c, bins) {
			return false
		}
		files, err := sourceFiles(c, bins, func(func(string) bool) bool { return false })
		visible := slices.DeleteFunc(files, func(name string) bool { return common.Excluded(c, name) })
		return err == nil && len(rootsIn(dir, cargoRootDirs[binaryKind], visible)) > 0
	})
}

// gonePackages returns a check for main repository labels into a directory that no longer exists.
func gonePackages(c *config.Config, pkg string) func(dep string) bool {
	from := label.New("", pkg, "")
	return func(dep string) bool {
		target := common.CanonicalLabel(from, dep)
		if c.RepoRoot == "" || target.Repo != "" || target.Relative || target.Pkg == pkg {
			return false
		}
		_, err := os.Stat(filepath.Join(c.RepoRoot, filepath.FromSlash(target.Pkg)))
		return errors.Is(err, fs.ErrNotExist)
	}
}
