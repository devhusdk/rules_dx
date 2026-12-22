package rust

import (
	"cmp"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func (l *rustLang) inheritWorkspace(args language.GenerateArgs, manifestPath string, manifest *cargoManifest) error {
	subject, ok := manifest.inheritsWorkspace()
	if !ok {
		return nil
	}
	rootRel, root, err := l.resolveWorkspaceRoot(args.Config.RepoRoot, args.Rel, manifest)
	if err != nil {
		return err
	}
	if root == nil {
		return fmt.Errorf("rust: %s: %s sets workspace = true but no parent %s declares [workspace]", manifestPath, subject, cargoManifestFile)
	}
	err = manifest.inheritWorkspaceDeps(args.Rel, rootRel, root)
	if err == nil {
		err = manifest.inheritWorkspacePackage(rootRel, root)
	}
	if err != nil {
		return fmt.Errorf("rust: %s: %v", manifestPath, err)
	}
	return nil
}

func escapesRepo(rel string) bool {
	return rel == ".." || strings.HasPrefix(rel, "../")
}

func (l *rustLang) resolveWorkspaceRoot(repoRoot, rel string, m *cargoManifest) (string, *cargoManifest, error) {
	lookup := func(dir string) (*cargoManifest, error) {
		if dir == rel {
			return m, nil
		}
		return l.cargoManifestAt(repoRoot, dir)
	}
	if m.workspacePath != "" {
		manifestPath := path.Join(rel, cargoManifestFile)
		rootRel := path.Clean(path.Join(rel, m.workspacePath))
		if rootRel == "." {
			rootRel = ""
		}
		if escapesRepo(rootRel) {
			return "", nil, fmt.Errorf("rust: %s: package.workspace %q leaves the repository", manifestPath, m.workspacePath)
		}
		root, err := lookup(rootRel)
		if err != nil {
			return "", nil, err
		}
		if root == nil || !root.workspaceRoot {
			return "", nil, fmt.Errorf("rust: %s: package.workspace points at %s which declares no [workspace]", manifestPath, path.Join(rootRel, cargoManifestFile))
		}
		return rootRel, root, nil
	}
	for dir := range common.Ancestors(rel) {
		root, err := lookup(dir)
		if err != nil {
			return "", nil, err
		}
		if root != nil && root.workspaceRoot {
			return dir, root, nil
		}
	}
	return "", nil, nil
}

func (l *rustLang) cargoManifestAt(repoRoot, rel string) (*cargoManifest, error) {
	if m, ok := l.workspaceRoots[rel]; ok {
		return m, nil
	}
	if l.workspaceRoots == nil {
		l.workspaceRoots = make(map[string]*cargoManifest)
	}
	manifestPath := path.Join(rel, cargoManifestFile)
	content, err := common.ReadOptional(filepath.Join(repoRoot, filepath.FromSlash(manifestPath)))
	if err != nil {
		return nil, fmt.Errorf("rust: %s: %w", manifestPath, err)
	}
	if content == nil {
		l.workspaceRoots[rel] = nil
		return nil, nil
	}
	m, err := parseCargoManifest(manifestPath, content)
	if err != nil {
		return nil, err
	}
	l.workspaceRoots[rel] = m
	return m, nil
}

func providerRelOf(rel, depPath string) string {
	providerRel := path.Clean(path.Join(rel, depPath))
	if providerRel == "." {
		providerRel = ""
	}
	return providerRel
}

func (l *rustLang) resolveRenamedProviders(args language.GenerateArgs, m *cargoManifest) error {
	for _, depMap := range []map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps} {
		for _, key := range slices.Sorted(maps.Keys(depMap)) {
			dep := depMap[key]
			if dep.external || !dep.renamed || dep.depPath == "" {
				continue
			}
			providerRel := providerRelOf(args.Rel, dep.depPath)
			if !escapesRepo(providerRel) {
				provider, err := l.cargoManifestAt(args.Config.RepoRoot, providerRel)
				if err != nil {
					return err
				}
				if provider != nil {
					dep.crate = provider.libCrateName()
				}
			}
			if dep.crate == "" {
				dep.crate, _ = CrateName(dep.label)
			}
			depMap[key] = dep
		}
	}
	return nil
}

func (l *rustLang) checkPathDepVersions(args language.GenerateArgs, manifestPath string, m *cargoManifest) error {
	for _, depMap := range []map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps} {
		for _, key := range slices.Sorted(maps.Keys(depMap)) {
			dep := depMap[key]
			if dep.external || dep.version == "" || dep.depPath == "" {
				continue
			}
			providerRel := providerRelOf(args.Rel, dep.depPath)
			providerPath := path.Join(providerRel, cargoManifestFile)
			var provider *cargoManifest
			if !escapesRepo(providerRel) {
				var err error
				if provider, err = l.cargoManifestAt(args.Config.RepoRoot, providerRel); err != nil {
					return err
				}
			}
			if provider == nil {
				return fmt.Errorf("rust: path dependency %q points at %s without a readable %s; fix the path", key, providerPath, cargoManifestFile)
			}
			provided := provider.version
			if provider.inheritVersion {
				_, root, err := l.resolveWorkspaceRoot(args.Config.RepoRoot, providerRel, provider)
				if err != nil {
					return err
				}
				provided = ""
				if root != nil {
					provided = root.workspaceVersion
				}
			}
			if provided == "" {
				return fmt.Errorf("rust: path dependency %q at %s declares no [package] version while %s requires %q; version the provider or drop the requirement", key, providerPath, manifestPath, dep.version)
			}
			if !versionReqSatisfied(provided, dep.version) {
				return fmt.Errorf("rust: path dependency %q provides version %s at %s, which does not satisfy %q required by %s", key, provided, providerPath, dep.version, manifestPath)
			}
		}
	}
	return nil
}

func (l *rustLang) generateCargo(args language.GenerateArgs, walked, files []string) language.GenerateResult {
	manifestPath := path.Join(args.Rel, cargoManifestFile)
	content, err := os.ReadFile(filepath.Join(args.Dir, cargoManifestFile))
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, err)
		return language.GenerateResult{}
	}
	manifest, err := parseCargoManifest(manifestPath, content)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	if manifest.virtual {
		return l.finish(args, walked, manifest.edition, language.GenerateResult{})
	}
	if manifest.build == nil && common.Excluded(args.Config, path.Join(args.Rel, "build.rs")) {
		manifest.build = &cargoBuild{path: "build.rs"}
	}
	if err := l.inheritWorkspace(args, manifestPath, manifest); err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	walkedSet, existsSet := setOf(walked), setOf(files)
	manifest.resolvePaths(func(name string) bool { return common.IsFile(args.Config, path.Join(args.Rel, name)) })
	if err := manifest.withImplicitTargets(existsSet, args.Rel, func(name string) bool { return common.Excluded(args.Config, name) }); err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, err)
		return language.GenerateResult{}
	}
	if err := l.checkPathDepVersions(args, manifestPath, manifest); err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	if err := l.resolveRenamedProviders(args, manifest); err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	sources := newCrateSources(func(name string) ([]byte, error) {
		return os.ReadFile(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(name)))
	})
	locked, err := l.lockedCratesOf(args.Config.RepoRoot, args.Rel, manifest)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	hub := hubForPackage(args.Config, args.File)
	owned := manifestHubCrates(hub, manifest)
	owners := make(map[string]sourceOwner)
	lib := siblingLib(manifest)
	libName := siblingLibName(args, lib, existsSet)
	for _, target := range manifest.targets {
		if target.excluded {
			continue
		}
		root := path.Join(args.Rel, target.path)
		if !existsSet[root] {
			if walkedSet[root] || inNestedPackage(args.Config, args.Rel, root) {
				continue
			}
			l.fail(common.InPackage(args.Rel), "rust: %s: Cargo target %s(%s) root %s does not exist", manifestPath, target.kind, target.name, target.path)
			continue
		}
		tree, loadErr := sources.load(root, func(name string) bool { return existsSet[name] })
		if loadErr != nil {
			l.fail(common.InPackage(args.Rel), "%v", loadErr)
			continue
		}
		includeDev := target.kind == testKind || target.kind == exampleKind || target.kind == benchKind
		if err := claimSources(owners, target.name, target.kind != libraryKind, tree); err != nil {
			l.fail(common.InPackage(args.Rel), "%v", err)
			continue
		}
		splitTests := excludesTestOnly(target) && hasTestOnly(tree)
		r := crateRule(dxKindFor(target), target.name, target.crate(), root, tree, args.Rel, splitTests)
		if target.discovered {
			r.SetPrivateAttr(derivedNameAttr, true)
		}
		yielding := target.discovered && !isLibraryKind(r.Kind())
		if yielding {
			r.SetPrivateAttr(yieldingAttr, true)
		}
		setInitialAttrs(args, r, manifest.edition)
		imports := importsForEdition(tree, manifest.edition, root)
		if target.kind == exampleKind || target.kind == benchKind {
			if err := validateExampleImports(args.Config, manifest, imports); err != nil {
				l.fail(common.InPackage(args.Rel), "rust: %s: target %s: %v", manifestPath, target.name, err)
				continue
			}
		} else if err := validateCargoImports(args.Config, manifest, target.kind, imports); err != nil {
			l.fail(common.InPackage(args.Rel), "rust: %s: target %s: %v", manifestPath, target.name, err)
			continue
		}
		used := importedCrates(imports, includeDev)
		crateLabels := exactCrateLabels(manifest, includeDev, used, libNameImports(args.Config, manifest, used, includeDev), hub, locked, false)
		pending := importedCrates(imports, includeDev)
		dropListedCrates(pending, existingDeps(args, manifest.edition, r), manifest, owned)
		policy := setCargoAttrs(r, manifest, includeDev, pending, libNameImports(args.Config, manifest, pending, includeDev), owned, crateLabels != nil)
		var resultImports targetImports
		if target.kind == exampleKind || target.kind == benchKind {
			resultImports = localCargoExampleImports(args.Config, manifest, imports)
		} else {
			resultImports = localCargoImports(args.Config, manifest, imports, includeDev)
		}
		resultImports.crateLabels = crateLabels
		resultImports.cargoDeps = policy
		linksLib := lib != nil && used[lib.crate()] && (dxKindFor(target) == binaryKind || dxKindFor(target) == benchmarkKind || target.kind == testKind)
		if linksLib {
			resultImports.linkLib(lib, libName)
		}
		if target.kind == testKind && !target.harness {
			r.SetAttr("use_libtest_harness", false)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, resultImports)
		if wantsUnitTest(target, tree) {
			var testName string
			switch target.kind {
			case exampleKind:
				testName = common.UnitTestName(target.name)
			case binaryKind:
				testName = common.UnitTestName(common.BinaryName(target.name))
			default:
				testName = common.UnitTestName(target.crate())
			}
			t := unitTestRule(testName, target.name, target.crate(), root, tree, args.Rel, splitTests)
			if yielding {
				t.SetPrivateAttr(yieldingAttr, true)
			}
			setInitialAttrs(args, t, manifest.edition)
			testUsed := importedCrates(imports, true)
			testLibNames := libNameImports(args.Config, manifest, testUsed, true)
			testLabels := exactCrateLabels(manifest, true, testUsed, testLibNames, hub, locked, crateLabels != nil)
			testPolicy := setCargoAttrs(t, manifest, true, testUsed, testLibNames, owned, testLabels != nil)
			var testImports targetImports
			if splitTests {
				testImports = localCargoImports(args.Config, manifest, imports, true)
				if linksLib {
					testImports.linkLib(lib, libName)
				}
			} else {
				testImports = localCargoImports(args.Config, manifest, targetImports{test: imports.test}, true)
				testImports.mirrorPaths = nil
			}
			testImports.crateLabels = testLabels
			testImports.cargoDeps = testPolicy
			result.Gen = append(result.Gen, t)
			result.Imports = append(result.Imports, testImports)
		}
	}
	if manifest.build != nil && !manifest.build.disabled {
		l.emitBuildScript(args, manifestPath, manifest, existsSet, sources, owners, &result)
	}
	if len(l.errors) > 0 {
		return language.GenerateResult{}
	}
	if len(result.Gen) == 0 {
		return l.finish(args, walked, manifest.edition, result)
	}
	if args.File == nil {
		// Gazelle can only add loads it knows globally, and the data.bzl load names the package.
		l.fail(common.InPackage(args.Rel), "rust: //%s: loading @%s//%s:data.bzl needs an existing BUILD.bazel; create an empty one", args.Rel, hub, manifest.packageName)
		return language.GenerateResult{}
	}
	dropsCall := make(map[*rule.Rule]bool)
	for i, r := range result.Gen {
		if imports, ok := result.Imports[i].(targetImports); ok && imports.cargoDeps.dropCall {
			dropsCall[r] = true
		}
	}
	result = l.finish(args, walked, manifest.edition, result)
	dropStaleAliasesCall(args.File, result.Gen)
	followManifest(args.File, result.Gen, manifest)
	loadCratesHub(args.File, hub, manifest.packageName, crateDataUse(args.File, result.Gen, dropsCall))
	return result
}

// hubForPackage prefers the directive, then the hub the file already loads crate data from.
func hubForPackage(c *config.Config, f *rule.File) string {
	if hub := cratesHub(c); hub != "" {
		return hub
	}
	if f != nil {
		for _, load := range f.Loads {
			if hub, ok := crateDataHub(load); ok {
				return hub
			}
		}
	}
	hub := common.HubName("cargo")
	if c != nil && c.ModuleToApparentName != nil {
		if apparent := c.ModuleToApparentName(hub); apparent != "" {
			return apparent
		}
	}
	return hub
}

// crateDataHub reports the hub of a per-package data.bzl load or a legacy root defs.bzl load.
func crateDataHub(load *rule.Load) (string, bool) {
	repo, rest, ok := strings.Cut(strings.TrimPrefix(load.Name(), "@"), "//")
	if !ok || repo == "" || !strings.HasPrefix(load.Name(), "@") || !slices.Contains(load.Symbols(), "aliases") {
		return "", false
	}
	if rest == ":defs.bzl" || (strings.HasSuffix(rest, ":data.bzl") && !strings.HasPrefix(rest, ":")) {
		return repo, true
	}
	return "", false
}

// crateDataUse over-approximates the hub data.bzl symbols the file calls once gen is merged into it.
func crateDataUse(f *rule.File, gen []*rule.Rule, dropsCall map[*rule.Rule]bool) map[string]bool {
	use := make(map[string]bool)
	var old []*rule.Rule
	if f != nil {
		old = f.Rules
	}
	replaced := make(map[*rule.Rule]map[string]bool)
	for _, r := range gen {
		prior := matchingRule(old, r)
		if prior == nil || prior.ShouldKeep() {
			continue
		}
		replaced[prior] = map[string]bool{
			"aliases": prior.Kind() == r.Kind() && rustKinds[r.Kind()].MergeableAttrs["aliases"] && !keptAttr(prior, "aliases"),
			"deps":    dropsCall[r] && !keptAttr(prior, "deps"),
		}
	}
	for _, r := range old {
		for _, key := range r.AttrKeys() {
			if !replaced[r][key] {
				markHubCalls(r.Attr(key), use)
			}
		}
	}
	for _, r := range gen {
		prior := matchingRule(old, r)
		for _, key := range []string{"aliases", "deps"} {
			if prior == nil || !keptAttr(prior, key) {
				markHubCalls(r.Attr(key), use)
			}
		}
	}
	return use
}

// dropStaleAliasesCall removes a hand-kept aliases = aliases() the manifest no longer needs, which gazelle's merge would keep as an opaque call.
func dropStaleAliasesCall(f *rule.File, gen []*rule.Rule) {
	for _, r := range gen {
		prior := matchingRule(f.Rules, r)
		if prior == nil || prior.ShouldKeep() || r.Attr("aliases") != nil || prior.Kind() != r.Kind() || keptAttr(prior, "aliases") {
			continue
		}
		hub := make(map[string]bool)
		markHubCalls(prior.Attr("aliases"), hub)
		if hub["aliases"] {
			prior.DelAttr("aliases")
		}
	}
}

func followManifest(f *rule.File, gen []*rule.Rule, manifest *cargoManifest) {
	for _, r := range gen {
		prior := matchingRule(f.Rules, r)
		if prior == nil || prior.ShouldKeep() || prior.Kind() != r.Kind() || r.Attr("crate_root") == nil {
			continue
		}
		for _, key := range []string{"edition", "pkg_name", "version"} {
			old, value := prior.AttrString(key), r.AttrString(key)
			if old == "" || old == value || keptAttr(prior, key) || key == "edition" && !manifest.declaresEdition {
				continue
			}
			if value != "" {
				prior.SetAttr(key, value)
			} else if key == "edition" && manifest.edition == rulesDxEdition {
				prior.DelAttr(key)
			}
		}
	}
}

// matchingRule mirrors gazelle's match: same name, else same kind and crate_root.
func matchingRule(old []*rule.Rule, r *rule.Rule) *rule.Rule {
	for _, prior := range old {
		if prior.Name() == r.Name() {
			return prior
		}
	}
	root := r.AttrString("crate_root")
	for _, prior := range old {
		if root != "" && prior.Kind() == r.Kind() && prior.AttrString("crate_root") == root {
			return prior
		}
	}
	return nil
}

func keptAttr(r *rule.Rule, key string) bool {
	return common.KeptAttr(r, key)
}

func markHubCalls(e bzl.Expr, use map[string]bool) {
	if e == nil {
		return
	}
	bzl.Walk(e, func(x bzl.Expr, _ []bzl.Expr) {
		if call, ok := x.(*bzl.CallExpr); ok {
			if id, ok := call.X.(*bzl.Ident); ok && (id.Name == "aliases" || id.Name == "all_crate_deps") {
				use[id.Name] = true
			}
		}
	})
}

func loadCratesHub(f *rule.File, hub, packageName string, use map[string]bool) {
	name := "@" + hub + "//" + packageName + ":data.bzl"
	var load *rule.Load
	for _, existing := range f.Loads {
		if existing.Name() == name {
			load = existing
			continue
		}
		if _, ok := crateDataHub(existing); ok {
			existing.Delete()
		}
	}
	if len(use) == 0 {
		if load != nil {
			load.Delete()
		}
		return
	}
	if load == nil {
		load = rule.NewLoad(name)
		load.Insert(f, 0)
	}
	for _, symbol := range []string{"aliases", "all_crate_deps"} {
		if use[symbol] {
			load.Add(symbol)
		} else {
			load.Remove(symbol)
		}
	}
}

func dxKindFor(target cargoTarget) string {
	switch target.kind {
	case exampleKind:
		return binaryKind
	case benchKind:
		return benchmarkKind
	case libraryKind:
		switch target.flavor {
		case "proc-macro":
			return procMacroKind
		case "cdylib":
			return sharedKind
		case "staticlib":
			return staticKind
		}
	}
	return target.kind
}

func wantsUnitTest(target cargoTarget, tree map[string]*FileFacts) bool {
	if target.kind == testKind || target.kind == benchKind {
		return false
	}
	if target.kind == exampleKind && !target.exampleTest {
		return false
	}
	return hasUnitTests(tree)
}

func (l *rustLang) emitBuildScript(args language.GenerateArgs, manifestPath string, manifest *cargoManifest, existsSet map[string]bool, sources *crateSources, owners map[string]sourceOwner, result *language.GenerateResult) {
	scriptName, err := BuildScriptName(manifest.packageName)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, err)
		return
	}
	root := path.Join(args.Rel, manifest.build.path)
	if common.Excluded(args.Config, root) {
		if script := existingRuleForRoot(args.File, scriptKind, manifest.build.path); script != nil {
			linkScript(result.Imports, script.Name())
		}
		return
	}
	if !existsSet[root] {
		l.fail(common.InPackage(args.Rel), "rust: %s: build script %s does not exist", manifestPath, manifest.build.path)
		return
	}
	tree, loadErr := sources.load(root, func(name string) bool { return existsSet[name] })
	if loadErr != nil {
		l.fail(common.InPackage(args.Rel), "%v", loadErr)
		return
	}
	if err := claimSources(owners, scriptName, false, tree); err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return
	}
	imports := importsForEdition(tree, manifest.edition, root)
	if err := validateBuildImports(args.Config, manifest, imports); err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: build script: %v", manifestPath, err)
		return
	}
	r := rule.NewRule(scriptKind, scriptName)
	r.SetPrivateAttr(includesAttr, includedFiles(tree, args.Rel, func(testOnly bool) bool { return !testOnly }))
	rel := manifest.build.path
	r.SetAttr("srcs", []string{rel})
	r.SetAttr("crate_root", rel)
	r.SetAttr("crate_name", scriptName)
	r.SetAttr("edition", manifest.edition)
	if manifest.version != "" {
		r.SetAttr("version", manifest.version)
	}
	r.SetAttr("pkg_name", manifest.packageName)
	r.SetAttr("crate_features", []string{})
	r.SetAttr("emit_warnings", true)
	r.SetAttr("use_cc_toolchain", 1)
	r.SetAttr("use_default_shell_env", 0)
	setScriptAttrs(r, manifest)
	linkScript(result.Imports, scriptName)
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, localCargoBuildImports(args.Config, manifest, imports))
}

func linkScript(imports []interface{}, name string) {
	for i, raw := range imports {
		if current, ok := raw.(targetImports); ok {
			current.scriptDep = name
			imports[i] = current
		}
	}
}

func inNestedPackage(c *config.Config, rel, name string) bool {
	nested := false
	for dir := range common.Parents(name) {
		if dir == rel {
			return nested && common.IsFile(c, name)
		}
		nested = nested || common.HasBuildFile(c, dir)
	}
	return false
}

type sourceOwner struct {
	name   string
	shared bool
}

func claimSources(owners map[string]sourceOwner, owner string, shared bool, tree map[string]*FileFacts) error {
	for source := range tree {
		if previous, ok := owners[source]; ok {
			if !previous.shared || !shared {
				return fmt.Errorf("rust: source %s is owned by both %s and %s", source, previous.name, owner)
			}
			continue
		}
		owners[source] = sourceOwner{name: owner, shared: shared}
	}
	return nil
}

func generatedClaims(rel string, gen []*rule.Rule) []common.Claimant {
	claimants := make([]common.Claimant, 0, len(gen))
	for _, r := range gen {
		source := path.Join(rel, r.AttrString("crate_root"))
		if crate := r.AttrString("crate"); crate != "" {
			source = "unit tests of " + crate
		}
		claimants = append(claimants, common.Claimant{Name: r.Name(), Source: source, Kind: r.Kind()})
	}
	return claimants
}

func checkDerivedNames(args language.GenerateArgs, gen []*rule.Rule) error {
	consumesGenerated := common.ConsumesGenerated(args)
	for _, r := range gen {
		existing := common.ExistingRule(args.File, r.Kind(), r.Name())
		if r.PrivateAttr(derivedNameAttr) == nil || existing == nil || existing.ShouldKeep() {
			continue
		}
		root := r.AttrString("crate_root")
		other, _ := common.LocalSource(args.Rel, effectiveCrateRoot(existing))
		if other == root || slices.Contains(common.LocalSources(args.File, existing, "srcs"), root) {
			continue
		}
		onDisk := common.IsFile(args.Config, path.Join(args.Rel, other)) || other == "" && common.HasSourceOnDisk(args, existing)
		if onDisk || consumesGenerated(existing) {
			return &common.CollisionError{Name: r.Name(), Claimants: []string{path.Join(args.Rel, root), "handwritten:" + r.Kind() + ":" + r.Name()}}
		}
	}
	return nil
}

type crateDepsCall struct {
	call     cargoCallExpr
	external bool
	unused   bool
	exact    bool
	owned    hubCrates
}

func (c crateDepsCall) dropsHandCall() bool {
	return !c.external || c.exact
}

func (c crateDepsCall) BzlExpr() bzl.Expr {
	if !c.external || c.unused || c.exact {
		return &bzl.ListExpr{}
	}
	return c.call.BzlExpr()
}

func (c crateDepsCall) Merge(other bzl.Expr) bzl.Expr {
	hand := c.owned.without(unmanagedDepsLabels(other, nil))
	selects := handSelects(other, nil)
	if c.dropsHandCall() {
		if len(selects) == 0 {
			return rule.ExprFromValue(hand)
		}
		return depsConcatExpr{extra: hand, selects: selects, multiLine: multiLineList(other)}.BzlExpr()
	}
	base := c.BzlExpr()
	if c.unused {
		base = handCrateDepsCall(other)
	}
	multiLine := multiLineList(other)
	if base == nil {
		return depsConcatExpr{extra: hand, selects: selects, multiLine: multiLine}.BzlExpr()
	}
	if len(hand) > 0 || len(selects) > 0 {
		return depsConcatExpr{base: base, extra: hand, selects: selects, multiLine: multiLine}.BzlExpr()
	}
	return base
}

func multiLineList(e bzl.Expr) bool {
	switch e := e.(type) {
	case *bzl.ListExpr:
		return e.ForceMultiLine
	case *bzl.BinaryExpr:
		return e.Op == "+" && (multiLineList(e.X) || multiLineList(e.Y))
	}
	return false
}

type aliasesUnionExpr struct {
	base  bzl.Expr
	extra map[string]string
}

func (c aliasesUnionExpr) BzlExpr() bzl.Expr {
	keys := slices.Sorted(maps.Keys(c.extra))
	dict := &bzl.DictExpr{ForceMultiLine: false}
	for _, k := range keys {
		dict.List = append(dict.List, &bzl.KeyValueExpr{Key: &bzl.StringExpr{Value: k}, Value: &bzl.StringExpr{Value: c.extra[k]}})
	}
	if c.base == nil {
		return dict
	}
	return &bzl.BinaryExpr{X: c.base, Op: "|", Y: dict}
}

func (c aliasesUnionExpr) Merge(bzl.Expr) bzl.Expr { return c.BzlExpr() }

func selectLabels(selects []bzl.Expr) map[string]bool {
	labels := make(map[string]bool)
	for _, sel := range selects {
		for _, name := range common.ExprSources(nil, sel) {
			labels[name] = true
		}
	}
	return labels
}

type depsConcatExpr struct {
	base      bzl.Expr
	extra     []string
	android   []string
	platform  map[string][]string
	selects   []bzl.Expr
	multiLine bool
	policy    cargoDeps
}

func (c depsConcatExpr) BzlExpr() bzl.Expr {
	var out bzl.Expr = c.base
	gates := map[string][]string{}
	if len(c.android) > 0 {
		gates[androidPlatformConstraint] = c.android
	}
	for k, v := range c.platform {
		if len(v) > 0 {
			gates[k] = v
		}
	}
	if len(c.extra) > 0 || (out == nil && len(gates) == 0 && len(c.selects) == 0) {
		extra := make([]bzl.Expr, len(c.extra))
		for i, dep := range c.extra {
			extra[i] = &bzl.StringExpr{Value: dep}
		}
		list := &bzl.ListExpr{List: extra, ForceMultiLine: c.multiLine}
		if out == nil {
			out = list
		} else {
			out = &bzl.BinaryExpr{X: out, Op: "+", Y: list}
		}
	}
	for _, k := range slices.Sorted(maps.Keys(gates)) {
		items := make([]bzl.Expr, len(gates[k]))
		for i, dep := range gates[k] {
			items[i] = &bzl.StringExpr{Value: dep}
		}
		var entries []*bzl.KeyValueExpr
		for _, key := range strings.Split(k, ",") {
			entries = append(entries, &bzl.KeyValueExpr{Key: &bzl.StringExpr{Value: key}, Value: &bzl.ListExpr{List: items}})
		}
		entries = append(entries, &bzl.KeyValueExpr{Key: &bzl.StringExpr{Value: "//conditions:default"}, Value: &bzl.ListExpr{}})
		out = common.Plus(out, &bzl.CallExpr{X: &bzl.Ident{Name: "select"}, List: []bzl.Expr{&bzl.DictExpr{List: entries, ForceMultiLine: true}}})
	}
	for _, sel := range c.selects {
		out = common.Plus(out, sel)
	}
	return out
}

func (c depsConcatExpr) Merge(other bzl.Expr) bzl.Expr {
	managed := make(map[string]bool, len(c.extra))
	for _, dep := range c.extra {
		managed[dep] = true
	}
	for _, dep := range c.android {
		managed[dep] = true
	}
	for _, deps := range c.platform {
		for _, dep := range deps {
			managed[dep] = true
		}
	}
	for dep := range managed {
		if name, local := strings.CutPrefix(dep, ":"); local && c.policy.pkg != "" {
			managed["//"+c.policy.pkg+":"+name] = true
			if c.policy.pkg == name || strings.HasSuffix(c.policy.pkg, "/"+name) {
				managed["//"+c.policy.pkg] = true
			}
		}
	}
	base := c.base
	if base == nil && !c.policy.dropCall {
		base = handCrateDepsCall(other)
	}
	hand := c.policy.owned.without(unmanagedDepsLabels(other, managed))
	selects := handSelects(other, c.gatedLabels())
	gated := selectLabels(selects)
	var extra []string
	for _, dep := range common.UnionStrings(c.extra, hand) {
		if !gated[dep] {
			extra = append(extra, dep)
		}
	}
	return depsConcatExpr{base: base, extra: extra, android: c.android, platform: c.platform, selects: selects, multiLine: multiLineList(other)}.BzlExpr()
}

func (c depsConcatExpr) gatedLabels() map[string]bool {
	gated := make(map[string]bool)
	for _, dep := range c.android {
		gated[dep] = true
	}
	for _, deps := range c.platform {
		for _, dep := range deps {
			gated[dep] = true
		}
	}
	return gated
}

func handSelects(other bzl.Expr, managed map[string]bool) []bzl.Expr {
	var out []bzl.Expr
	var walk func(e bzl.Expr)
	walk = func(e bzl.Expr) {
		switch e := e.(type) {
		case *bzl.BinaryExpr:
			if e.Op == "+" {
				walk(e.X)
				walk(e.Y)
			}
		case *bzl.CallExpr:
			if common.IsSelect(e) && !selectNamesManaged(e, managed) {
				out = append(out, e)
			}
		}
	}
	if other != nil {
		walk(other)
	}
	return out
}

func selectNamesManaged(sel *bzl.CallExpr, managed map[string]bool) bool {
	return slices.ContainsFunc(common.ExprSources(nil, sel), func(name string) bool { return managed[name] })
}

func handCrateDepsCall(e bzl.Expr) bzl.Expr {
	switch e := e.(type) {
	case *bzl.CallExpr:
		if id, ok := e.X.(*bzl.Ident); ok && id.Name == "all_crate_deps" {
			return e
		}
	case *bzl.BinaryExpr:
		if call := handCrateDepsCall(e.X); call != nil {
			return call
		}
		return handCrateDepsCall(e.Y)
	}
	return nil
}

func unmanagedDepsLabels(other bzl.Expr, managed map[string]bool) []string {
	var out []string
	var walk func(e bzl.Expr)
	walk = func(e bzl.Expr) {
		switch e := e.(type) {
		case *bzl.ListExpr:
			for _, item := range e.List {
				if s, ok := item.(*bzl.StringExpr); ok && !managed[s.Value] {
					out = append(out, s.Value)
				}
			}
		case *bzl.BinaryExpr:
			if e.Op == "+" {
				walk(e.X)
				walk(e.Y)
			}
		}
	}
	if other != nil {
		walk(other)
	}
	sort.Strings(out)
	return out
}

type cargoCallExpr struct {
	name         string
	includeDev   bool
	includeBuild bool
}

func cargoCall(name string, includeDev bool) cargoCallExpr {
	return cargoCallExpr{name: name, includeDev: includeDev}
}

func cargoBuildCall() cargoCallExpr {
	return cargoCallExpr{name: "aliases", includeBuild: true}
}

func (c cargoCallExpr) BzlExpr() bzl.Expr {
	var args []bzl.Expr
	if c.name == "aliases" {
		return &bzl.CallExpr{X: &bzl.Ident{Name: c.name}}
	}
	if !c.includeBuild {
		args = append(args, &bzl.AssignExpr{LHS: &bzl.Ident{Name: "normal"}, Op: "=", RHS: &bzl.Ident{Name: "True"}})
	}
	if c.includeDev {
		args = append(args, &bzl.AssignExpr{LHS: &bzl.Ident{Name: "normal_dev"}, Op: "=", RHS: &bzl.Ident{Name: "True"}})
	}
	if c.includeBuild {
		args = append(args, &bzl.AssignExpr{LHS: &bzl.Ident{Name: "build"}, Op: "=", RHS: &bzl.Ident{Name: "True"}})
	}
	return &bzl.CallExpr{X: &bzl.Ident{Name: c.name}, List: args}
}

func (c cargoCallExpr) Merge(bzl.Expr) bzl.Expr { return c.BzlExpr() }

func sourceFiles(c *config.Config, rel string, lists func(match func(src string) bool) bool) ([]string, error) {
	var files []string
	err := common.WalkDir(c, rel, func(name string, entry fs.DirEntry, err error) error {
		if err != nil {
			if name == rel || lists(func(src string) bool { return strings.HasPrefix(src, relativeTo(rel, name)+"/") }) {
				return err
			}
			common.NoteSkipped(languageName, name, err)
			return nil
		}
		if entry.IsDir() && name != rel {
			if strings.HasPrefix(entry.Name(), ".") || entry.Name() == "bazel-bin" || entry.Name() == "bazel-out" {
				return fs.SkipDir
			}
			if common.HasBuildFile(c, name) {
				return fs.SkipDir
			}
		}
		if !strings.HasSuffix(entry.Name(), ".rs") || entry.IsDir() {
			return nil
		}
		if err := checkRegular(c, name, entry); err != nil {
			if lists(func(src string) bool { return src == relativeTo(rel, name) }) {
				return err
			}
			return nil
		}
		files = append(files, name)
		return nil
	})
	if err != nil {
		return nil, err
	}
	sort.Strings(files)
	return files, nil
}

func hasUnitTests(tree map[string]*FileFacts) bool {
	for _, facts := range tree {
		if facts.HasTestAttr || facts.HasCfgTest || facts.InnerCfgTest {
			return true
		}
	}
	return false
}

const (
	unitTestOfAttr  = "dx_unit_test_of"
	derivedNameAttr = "dx_derived_name"
	yieldingAttr    = "dx_yielding"
)

func excludesTestOnly(target cargoTarget) bool {
	switch target.kind {
	case libraryKind:
		return target.flavor == ""
	case binaryKind:
		return true
	}
	return false
}

func hasTestOnly(tree map[string]*FileFacts) bool {
	for _, facts := range tree {
		if facts.TestOnly {
			return true
		}
	}
	return false
}

func crateRule(kind, name, crateName, root string, tree map[string]*FileFacts, pkg string, excludeTestOnly bool) *rule.Rule {
	r := rule.NewRule(kind, name)
	srcs := make([]string, 0, len(tree))
	for source, facts := range tree {
		if excludeTestOnly && facts.TestOnly {
			continue
		}
		srcs = append(srcs, strings.TrimPrefix(source, strings.TrimSuffix(pkg, "/")+"/"))
	}
	sort.Strings(srcs)
	r.SetAttr("srcs", common.KeepSelects(pkg, srcs))
	r.SetAttr("crate_root", strings.TrimPrefix(root, strings.TrimSuffix(pkg, "/")+"/"))
	r.SetAttr("crate_name", crateName)
	r.SetPrivateAttr(includesAttr, includedFiles(tree, pkg, func(testOnly bool) bool { return kind == testKind || !testOnly }))
	if kind == testKind {
		common.SizeSmall(r)
	}
	return r
}

func setInitialAttrs(args language.GenerateArgs, r *rule.Rule, edition string) {
	if isLibraryKind(r.Kind()) && common.ShouldSetVisibility(args) {
		r.SetAttr("visibility", []string{"//visibility:public"})
	}
	if r.Attr("crate_root") != nil && (edition != rulesDxEdition || r.Kind() == benchmarkKind) {
		r.SetAttr("edition", edition)
	}
}

func unitTestRule(name, of, crateName, root string, tree map[string]*FileFacts, pkg string, selfContained bool) *rule.Rule {
	var t *rule.Rule
	if selfContained {
		t = crateRule(testKind, name, crateName, root, tree, pkg, false)
	} else {
		t = rule.NewRule(testKind, name)
		t.SetAttr("crate", ":"+of)
		t.SetPrivateAttr(includesAttr, includedFiles(tree, pkg, func(testOnly bool) bool { return testOnly }))
		common.SizeSmall(t)
	}
	t.SetPrivateAttr(unitTestOfAttr, of)
	return t
}

func unitTestOf(r *rule.Rule) string {
	if r.Kind() != testKind {
		return ""
	}
	of, _ := r.PrivateAttr(unitTestOfAttr).(string)
	return of
}

func importsFor(tree map[string]*FileFacts) targetImports {
	return importsForEdition(tree, "2021", "")
}

func importsForEdition(tree map[string]*FileFacts, edition, crateRoot string) targetImports {
	sets := [2]map[string]bool{{}, {}}
	scopes := make(map[string]map[string]bool)
	declare := func(file, scope, name string) {
		key := file + "\x00" + scope
		if scopes[key] == nil {
			scopes[key] = make(map[string]bool)
		}
		scopes[key][name] = true
	}
	for file, facts := range tree {
		for _, module := range facts.Modules {
			declare(file, module.Scope, module.Name)
		}
		for _, local := range facts.Locals {
			declare(file, local.Scope, local.Name)
		}
		for _, ext := range facts.Externs {
			if ext.As != "" {
				declare(file, ext.Scope, ext.As)
			}
		}
		if edition == "2015" {
			continue
		}
		for _, use := range facts.Uses {
			if name := usedName(use); name != "" {
				declare(file, use.Scope, name)
			}
		}
	}
	if edition != "2015" {
		importSuperGlobs(tree, scopes)
	}
	for file, facts := range tree {
		for _, use := range facts.Uses {
			root := useRoot(use.Path)
			if scopes[file+"\x00"+use.Scope][root] {
				continue
			}
			if edition == "2015" && scopes[crateRoot+"\x00"][root] {
				continue
			}
			addImport(sets, root, use.CfgTest)
		}
		for _, ext := range facts.Externs {
			name := ext.Name
			if builtinRoot(name) {
				continue
			}
			addImport(sets, name, ext.CfgTest)
		}
	}
	refs := [2]map[string]bool{{}, {}}
	for _, facts := range tree {
		names := fileNames(facts)
		for _, ref := range facts.PathRefs {
			if pathRefCandidate(ref.Path, names) {
				addImport(refs, ref.Path, ref.CfgTest)
			}
		}
	}
	result := targetImports{}
	for imp := range sets[0] {
		result.production = append(result.production, imp)
	}
	for imp := range sets[1] {
		result.test = append(result.test, imp)
	}
	for imp := range refs[0] {
		if !sets[0][imp] {
			result.pathRefs = append(result.pathRefs, imp)
		}
	}
	for imp := range refs[1] {
		if !sets[0][imp] && !sets[1][imp] && !refs[0][imp] {
			result.pathRefsTest = append(result.pathRefsTest, imp)
		}
	}
	sort.Strings(result.production)
	sort.Strings(result.test)
	sort.Strings(result.pathRefs)
	sort.Strings(result.pathRefsTest)
	return result
}

func importSuperGlobs(tree map[string]*FileFacts, scopes map[string]map[string]bool) {
	type edge struct{ into, from string }
	var edges []edge
	for file, facts := range tree {
		for _, use := range facts.Uses {
			if from, ok := superGlobSource(tree, file, use); ok {
				edges = append(edges, edge{into: file + "\x00" + use.Scope, from: from})
			}
		}
	}
	for changed := true; changed; {
		changed = false
		for _, e := range edges {
			if scopes[e.into] == nil {
				scopes[e.into] = make(map[string]bool)
			}
			for name := range scopes[e.from] {
				if !scopes[e.into][name] {
					scopes[e.into][name] = true
					changed = true
				}
			}
		}
	}
}

func superGlobSource(tree map[string]*FileFacts, file string, use UseDecl) (string, bool) {
	segments := strings.Split(use.Path, "::")
	if !use.Glob || len(segments) < 2 {
		return "", false
	}
	scope := use.Scope
	for _, segment := range segments[:len(segments)-1] {
		if segment != "super" {
			return "", false
		}
		switch {
		case scope != "":
			scope = strings.TrimSuffix(path.Dir(scope), ".")
		case tree[file].Parent != "":
			file, scope = tree[file].Parent, tree[file].ParentScope
		default:
			return "", false
		}
	}
	return file + "\x00" + scope, true
}

func fileNames(facts *FileFacts) map[string]bool {
	names := make(map[string]bool)
	for _, module := range facts.Modules {
		names[module.Name] = true
	}
	for _, local := range facts.Locals {
		names[local.Name] = true
	}
	for _, ext := range facts.Externs {
		if ext.As != "" {
			names[ext.As] = true
		}
	}
	for _, use := range facts.Uses {
		parts := strings.Split(use.Path, "::")
		names[parts[len(parts)-1]] = true
	}
	return names
}

func pathRefCandidate(root string, names map[string]bool) bool {
	if builtinRoot(root) || names[root] || primitiveTypes[root] {
		return false
	}
	c := root[0]
	return c == '_' || c >= 'a' && c <= 'z'
}

var primitiveTypes = map[string]bool{
	"bool": true, "char": true, "str": true,
	"u8": true, "u16": true, "u32": true, "u64": true, "u128": true, "usize": true,
	"i8": true, "i16": true, "i32": true, "i64": true, "i128": true, "isize": true,
	"f32": true, "f64": true,
}

func usedName(use UseDecl) string {
	if use.Glob || strings.HasPrefix(use.Path, "::") {
		return ""
	}
	parts := strings.Split(use.Path, "::")
	if len(parts) < 2 {
		return ""
	}
	return parts[len(parts)-1]
}

func useRoot(raw string) string {
	return strings.Split(strings.TrimPrefix(raw, "::"), "::")[0]
}

func builtinRoot(root string) bool {
	return root == "" || root == "crate" || root == "self" || root == "super" || root == "std" || root == "core" || root == "alloc"
}

func addImport(sets [2]map[string]bool, root string, test bool) {
	if builtinRoot(root) {
		return
	}
	index := 0
	if test {
		index = 1
	}
	sets[index][root] = true
}

func mergeStale(args language.GenerateArgs, files []string, edition string, rivals map[*rule.Rule]bool, result language.GenerateResult) language.GenerateResult {
	if args.File == nil {
		return result
	}
	desired := ruleKeys(result.Gen)
	stays := remainingRules(args, files, edition, rivals, result.Gen, result.Gen)
	missing, gone := absentSources(args)
	for _, existing := range args.File.Rules {
		if _, owned := rustKinds[existing.Kind()]; !owned || desired[ruleKey(existing)] {
			continue
		}
		if stays(existing) {
			if !lacksCrate(existing, missing) {
				dropSources(existing, gone)
			}
			continue
		}
		result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
	}
	return result
}

func ruleKey(r *rule.Rule) string { return r.Kind() + "\x00" + r.Name() }

func ruleKeys(rules []*rule.Rule) map[string]bool {
	keys := make(map[string]bool, len(rules))
	for _, r := range rules {
		keys[ruleKey(r)] = true
	}
	return keys
}

func absentSources(args language.GenerateArgs) (missing, gone func(src string) bool) {
	mayBeOutput := common.MayBeOutput(args, rustKinds)
	missing = func(src string) bool {
		name, local := common.LocalSource(args.Rel, src)
		return local && !common.Exists(args.Config, path.Join(args.Rel, name))
	}
	gone = func(src string) bool {
		name, _ := common.LocalSource(args.Rel, src)
		return name == src && missing(src) && !mayBeOutput(name)
	}
	return missing, gone
}

func remainingRules(args language.GenerateArgs, files []string, edition string, rivals map[*rule.Rule]bool, gen, settled []*rule.Rule) func(*rule.Rule) bool {
	if args.File == nil {
		return func(*rule.Rule) bool { return false }
	}
	desired := ruleKeys(settled)
	claimed := make(map[string]bool)
	for _, r := range gen {
		for _, src := range r.AttrStrings("srcs") {
			claimed[path.Join(args.Rel, src)] = true
		}
	}
	unclaimed := make(map[string]bool, len(files))
	for _, name := range files {
		if !claimed[name] {
			unclaimed[name] = true
		}
	}
	consumesGenerated := common.ConsumesGenerated(args)
	missing, gone := absentSources(args)
	byName := make(map[string]*rule.Rule, len(args.File.Rules))
	for _, existing := range args.File.Rules {
		byName[existing.Name()] = existing
	}
	handwritten := func(r *rule.Rule) bool {
		return !couldHaveGenerated(args, edition, r, gen) || setsOwnCrate(args.File, r, gen)
	}
	var stays func(existing *rule.Rule, seen map[string]bool) bool
	stays = func(existing *rule.Rule, seen map[string]bool) bool {
		if existing.Kind() == corpusKind && !isGeneratedCorpusName(existing.Name()) {
			return true
		}
		if common.HasComputedSources(existing) || rivals[existing] || consumesGenerated(existing) ||
			slices.ContainsFunc(existing.AttrStrings("srcs"), func(src string) bool { return unclaimed[path.Join(args.Rel, src)] }) {
			return true
		}
		if existing.Kind() == corpusKind || lacksCrate(existing, gone) {
			return false
		}
		if lacksCrate(existing, missing) {
			return handwritten(existing)
		}
		crate, local := strings.CutPrefix(existing.AttrString("crate"), ":")
		if existing.Attr("crate") != nil && !local {
			return true
		}
		seen[existing.Name()] = true
		if target := byName[crate]; target != nil && !seen[target.Name()] {
			if _, owned := rustKinds[target.Kind()]; !owned {
				return true
			}
			if !desired[ruleKey(target)] {
				return stays(target, seen)
			}
		}
		return handwritten(existing)
	}
	return func(existing *rule.Rule) bool { return stays(existing, map[string]bool{}) }
}

func lacksCrate(r *rule.Rule, absent func(src string) bool) bool {
	if root := effectiveCrateRoot(r); root != "" {
		return absent(root)
	}
	srcs := common.ExprSources(nil, r.Attr("srcs"))
	return r.Attr("crate") == nil && len(srcs) > 0 && !slices.ContainsFunc(srcs, func(src string) bool { return !absent(src) })
}

func dropSources(r *rule.Rule, drop func(src string) bool) {
	list, ok := r.Attr("srcs").(*bzl.ListExpr)
	if !ok || r.ShouldKeep() || keptAttr(r, "srcs") {
		return
	}
	updated := *list
	updated.List = slices.DeleteFunc(slices.Clone(list.List), func(item bzl.Expr) bool {
		str, ok := item.(*bzl.StringExpr)
		return ok && !rule.ShouldKeep(item) && drop(str.Value)
	})
	if len(updated.List) < len(list.List) {
		r.SetAttr("srcs", &updated)
	}
}

func siblingLib(manifest *cargoManifest) *cargoTarget {
	for i, target := range manifest.targets {
		if target.kind == libraryKind && target.flavor == "" {
			return &manifest.targets[i]
		}
	}
	for i, target := range manifest.targets {
		if target.kind == libraryKind {
			return &manifest.targets[i]
		}
	}
	return nil
}

func siblingLibName(args language.GenerateArgs, lib *cargoTarget, existsSet map[string]bool) string {
	if lib == nil {
		return ""
	}
	if !lib.excluded {
		if existsSet[path.Join(args.Rel, lib.path)] {
			return lib.name
		}
		return ""
	}
	if args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		return r.Name() == lib.name && isLibraryKind(r.Kind()) && effectiveCrateName(r) == lib.crate()
	}) {
		return lib.name
	}
	return ""
}

func (t *targetImports) linkLib(lib *cargoTarget, name string) {
	if name != "" {
		t.siblingLib = name
		return
	}
	t.production = append(t.production, lib.crate())
	noteDeferred(t, lib.crate())
}

func existingRuleForRoot(file *rule.File, kind, root string) *rule.Rule {
	if file == nil {
		return nil
	}
	for _, r := range file.Rules {
		if r.Kind() == kind && effectiveCrateRoot(r) == root {
			return r
		}
	}
	return nil
}

func existingDeps(args language.GenerateArgs, edition string, r *rule.Rule) bzl.Expr {
	root := r.AttrString("crate_root")
	existing := closestRule(args, edition, r, func(existing *rule.Rule) bool { return hasCrateRoot(args.Rel, existing, root) })
	if existing == nil {
		return nil
	}
	return existing.Attr("deps")
}

func closestRule(args language.GenerateArgs, edition string, r *rule.Rule, match func(*rule.Rule) bool) *rule.Rule {
	if args.File == nil {
		return nil
	}
	var closest *rule.Rule
	best := 0
	for _, existing := range args.File.Rules {
		if existing.Kind() != r.Kind() || !match(existing) {
			continue
		}
		score := 1
		if existing.Name() == r.Name() {
			score += 4
		}
		if effectiveCrateName(existing) == effectiveCrateName(r) {
			score += 2
		}
		if couldHaveGenerated(args, edition, existing, []*rule.Rule{r}) {
			score++
		}
		if score > best {
			closest, best = existing, score
		}
	}
	return closest
}

func dropListedCrates(used map[string]bool, deps bzl.Expr, manifest *cargoManifest, owned hubCrates) {
	listed := make(map[string]bool)
	for _, dep := range owned.without(unmanagedDepsLabels(deps, nil)) {
		if strings.HasPrefix(dep, "@") {
			// Hub crates are @hub//name; legacy hubs used @hub//:name.
			listed[dep[strings.LastIndexAny(dep, ":/")+1:]] = true
		}
	}
	for name := range used {
		dep, ok := manifest.normalDeps[name]
		if !ok || !dep.external {
			dep, ok = manifest.devDeps[name]
		}
		if ok && dep.external && (listed[name] || listed[dep.label]) {
			delete(used, name)
		} else if listedUnderLibName(name, listed, manifest) {
			delete(used, name)
		}
	}
}

func listedUnderLibName(name string, listed map[string]bool, manifest *cargoManifest) bool {
	for _, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps} {
		for _, dep := range deps {
			if dep.external && listed[dep.label] && (name == strings.ReplaceAll(dep.label, "-", "_") || name == strings.ReplaceAll(dep.label, "-", "")) {
				return true
			}
		}
	}
	return false
}

func importedCrates(imports targetImports, test bool) map[string]bool {
	used := make(map[string]bool)
	names := [][]string{imports.production, imports.pathRefs}
	if test {
		names = append(names, imports.test, imports.pathRefsTest)
	}
	for _, list := range names {
		for _, name := range list {
			used[name] = true
		}
	}
	return used
}

func couldHaveGenerated(args language.GenerateArgs, edition string, r *rule.Rule, gen []*rule.Rule) bool {
	if slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool {
		name, _ := common.LocalSource(args.Rel, src)
		return name != src
	}) {
		return false
	}
	fresh := crateRule(r.Kind(), "", "", "", nil, args.Rel, false)
	setInitialAttrs(args, fresh, edition)
	common.MarkFixtureTestonly(args, fresh)
	root := effectiveCrateRoot(r)
	copied := func(attr string) bool {
		return root != "" && slices.ContainsFunc(gen, func(from *rule.Rule) bool {
			if effectiveCrateRoot(from) != root {
				return false
			}
			if from.Kind() != r.Kind() {
				if r.Kind() != testKind || !slices.Contains(crateInheritedAttrs, attr) {
					return false
				}
				if from = common.ExistingRule(args.File, from.Kind(), from.Name()); from == nil {
					return false
				}
			}
			return sameValue(from.Attr(attr), r.Attr(attr))
		})
	}
	info := rustKinds[r.Kind()]
	return !slices.ContainsFunc(r.AttrKeys(), func(attr string) bool {
		if attr == compileDataAttr {
			return !lostItsCrate(args, r)
		}
		managed := attr == "name" || info.MergeableAttrs[attr] || info.ResolveAttrs[attr]
		return !managed && !sameValue(fresh.Attr(attr), r.Attr(attr)) && !copied(attr)
	})
}

func setsOwnCrate(file *rule.File, r *rule.Rule, gen []*rule.Rule) bool {
	crate, root := r.AttrString("crate"), effectiveCrateRoot(r)
	var twins []*rule.Rule
	for _, from := range gen {
		if crate != "" && from.AttrString("crate") == crate || root != "" && effectiveCrateRoot(from) == root {
			twins = append(twins, from)
			if old := common.ExistingRule(file, from.Kind(), from.Name()); old != nil {
				twins = append(twins, old)
			}
		}
	}
	copied := func(same func(twin *rule.Rule) bool) bool { return slices.ContainsFunc(twins, same) }
	if r.Attr("crate_name") != nil && (crate != "" || !copied(func(twin *rule.Rule) bool { return effectiveCrateName(twin) == effectiveCrateName(r) })) {
		return true
	}
	deps := r.Attr("deps")
	if list, ok := deps.(*bzl.ListExpr); deps == nil || ok && len(list.List) == 0 || hasUnitTestName(file, r) {
		return false
	}
	return !copied(func(twin *rule.Rule) bool { return sameValue(twin.Attr("deps"), deps) })
}

func hasUnitTestName(file *rule.File, r *rule.Rule) bool {
	stem, ok := strings.CutSuffix(r.Name(), "_test")
	if !ok || r.Kind() != testKind {
		return false
	}
	for strings.HasSuffix(stem, "_unit") {
		stem = strings.TrimSuffix(stem, "_unit")
	}
	names := []string{r.AttrString("crate_name")}
	if crate, ok := strings.CutPrefix(cmp.Or(r.AttrString("crate"), r.AttrString("coverage_lib")), ":"); ok {
		names = append(names, crate, common.BinaryName(crate))
		for _, target := range file.Rules {
			if target.Name() == crate {
				names = append(names, effectiveCrateName(target))
			}
		}
	}
	return slices.Contains(names, stem)
}

func sameValue(a, b bzl.Expr) bool {
	if a == nil || b == nil {
		return a == b
	}
	if x, y := plainStrings(a), plainStrings(b); x != nil && y != nil {
		return slices.Equal(x, y)
	}
	return bzl.FormatString(a) == bzl.FormatString(b)
}
