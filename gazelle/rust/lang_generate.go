package rust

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
	"syscall"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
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
		if root != nil && root.workspaceRoot && !root.excludes(dir, rel) {
			return dir, root, nil
		}
	}
	return "", nil, nil
}

func (m *cargoManifest) excludes(dir, rel string) bool {
	covers := func(entry string) bool {
		prefix := path.Join(dir, entry)
		return rel == prefix || strings.HasPrefix(rel, prefix+"/")
	}
	return slices.ContainsFunc(m.workspaceExclude, covers) && !slices.ContainsFunc(m.workspaceMembers, covers)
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

func (l *rustLang) workspaceDir(repoRoot, rel string, m *cargoManifest) (string, error) {
	dir, root, err := l.resolveWorkspaceRoot(repoRoot, rel, m)
	if root == nil {
		dir = rel
	}
	return dir, err
}

func (l *rustLang) resolveProviderCrates(args language.GenerateArgs, m *cargoManifest) error {
	workspace, err := l.workspaceDir(args.Config.RepoRoot, args.Rel, m)
	if err != nil {
		return err
	}
	for _, depMap := range []map[string]cargoDependency{m.normalDeps, m.devDeps, m.buildDeps} {
		for _, key := range slices.Sorted(maps.Keys(depMap)) {
			dep := depMap[key]
			if dep.external || dep.depPath == "" {
				continue
			}
			providerRel := providerRelOf(args.Rel, dep.depPath)
			dep.outside = escapesRepo(providerRel)
			m.outsidePathDep = m.outsidePathDep || dep.outside
			if !dep.outside {
				provider, manifestErr := l.cargoManifestAt(args.Config.RepoRoot, providerRel)
				if manifestErr != nil {
					return manifestErr
				}
				if provider != nil {
					dep.crate = provider.libCrateName()
					from, rootErr := l.workspaceDir(args.Config.RepoRoot, providerRel, provider)
					if rootErr != nil {
						return rootErr
					}
					m.outsidePathDep = m.outsidePathDep || from != workspace
				}
			}
			if dep.crate == "" {
				if crate, nameErr := CrateName(dep.label); nameErr == nil {
					dep.crate = crate
				}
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
			if escapesRepo(providerRel) {
				continue
			}
			providerPath := path.Join(providerRel, cargoManifestFile)
			provider, err := l.cargoManifestAt(args.Config.RepoRoot, providerRel)
			if err != nil {
				return err
			}
			if provider == nil {
				return fmt.Errorf("rust: path dependency %q points at %s without a readable %s; fix the path", key, providerPath, cargoManifestFile)
			}
			provided := provider.version
			if provider.inheritVersion {
				_, root, rootErr := l.resolveWorkspaceRoot(args.Config.RepoRoot, providerRel, provider)
				if rootErr != nil {
					return rootErr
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
	manifest, err := l.readManifest(args)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	defaults := manifest.defaults()
	written := args.File
	args = common.WithoutRules(args, isDevVariant)
	if manifest.virtual {
		return l.finish(args, walked, defaults, language.GenerateResult{})
	}
	walkedSet, existsSet := setOf(walked), setOf(files)
	manifest.resolvePaths(func(name string) bool { return common.IsFile(args.Config, path.Join(args.Rel, name)) })
	discoverable, err := withHiddenTestRoots(args, files)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, err)
		return language.GenerateResult{}
	}
	if withErr := manifest.withImplicitTargets(discoverable, args.Rel, func(name string) bool { return common.Excluded(args.Config, name) }); withErr != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, withErr)
		return language.GenerateResult{}
	}
	if checkErr := l.checkPathDepVersions(args, manifestPath, manifest); checkErr != nil {
		l.fail(common.InPackage(args.Rel), "%v", checkErr)
		return language.GenerateResult{}
	}
	if resolveErr := l.resolveProviderCrates(args, manifest); resolveErr != nil {
		l.fail(common.InPackage(args.Rel), "%v", resolveErr)
		return language.GenerateResult{}
	}
	prefetchFacts(args.Config.RepoRoot)
	sources := newCrateSources(func(name string) ([]byte, error) {
		return os.ReadFile(filepath.Join(args.Config.RepoRoot, filepath.FromSlash(name)))
	})
	locked, err := l.lockedCratesOf(args.Config.RepoRoot, args.Rel, manifest)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "%v", err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	hub := l.hubForPackage(args.Config, args.File, args.Rel, manifest)
	owned := manifestHubCrates(hub.owned, manifest)
	owners := make(map[string]sourceOwner)
	lib := siblingLib(manifest)
	libName := siblingLibName(args, lib, existsSet)
	var leftOut []leftOutCrate
	sources.parseAhead(builtRoots(args.Rel, manifest, existsSet), func(name string) bool { return existsSet[name] })
	var libs []devLibrary
	for _, target := range manifest.targets {
		if target.excluded {
			continue
		}
		root := path.Join(args.Rel, target.path)
		if !existsSet[root] {
			if inNestedPackage(args.Config, args.Rel, root) {
				noticeNestedTarget(args.Config, root, target.logical)
				continue
			}
			if walkedSet[root] {
				continue
			}
			l.fail(common.InPackage(args.Rel), "rust: %s: Cargo target %s(%s) root %s does not exist", manifestPath, target.kind, target.name, target.path)
			continue
		}
		if len(target.missingFeatures) > 0 {
			leftOut = append(leftOut, leftOutCrate{
				root:   target.path,
				kinds:  rustKinds,
				names:  []string{target.name, common.BinaryName(target.name), common.UnitTestName(target.name), common.UnitTestName(common.BinaryName(target.name))},
				notice: fmt.Sprintf("is in no target: Cargo builds %s only with the features %s, and dx turns on only the default features; write the target by hand with crate_features", target.logical, strings.Join(target.missingFeatures, ", ")),
			})
			continue
		}
		tree, loadErr := sources.load(root, func(name string) bool { return existsSet[name] })
		if loadErr != nil {
			l.fail(common.InPackage(args.Rel), "%v", loadErr)
			continue
		}
		if target.kind == testKind && target.discovered && rootsTestLibrary(args, relativeTo(args.Rel, root)) {
			continue
		}
		includeDev := target.kind == testKind || target.kind == exampleKind || target.kind == benchKind
		if claimErr := claimSources(owners, target.name, target.kind != libraryKind, tree); claimErr != nil {
			l.fail(common.InPackage(args.Rel), "%v", claimErr)
			continue
		}
		if target.kind == testKind && target.harness && !mayHoldTests(tree) {
			continue
		}
		if target.kind == testKind {
			l.requireTestsDir(args, root)
		}
		splitTests := excludesTestOnly(target) && hasTestOnly(tree)
		r := crateRule(dxKindFor(target), target.name, target.crate(), root, tree, args.Rel, splitTests)
		if target.discovered {
			r.SetPrivateAttr(derivedNameAttr, true)
		}
		for _, crateType := range target.otherCrateTypes {
			kind := crateTypeKinds[crateType]
			leftOut = append(leftOut, leftOutCrate{
				root:   target.path,
				kinds:  map[string]rule.KindInfo{kind: {}},
				notice: fmt.Sprintf("is built only as a %s: %s also asks for crate-type %q; write a %s by hand if you need it", libraryKind, manifestPath, crateType, kind),
			})
		}
		setInitialAttrs(args, r, defaults)
		imports := importsForEdition(tree, manifest.edition, root)
		if target.kind == exampleKind || target.kind == benchKind {
			if validateErr := validateExampleImports(args.Config, manifest, imports); validateErr != nil {
				l.fail(common.InPackage(args.Rel), "rust: %s: target %s: %v", manifestPath, target.name, validateErr)
				continue
			}
		} else if validateErr := validateCargoImports(args.Config, manifest, target.kind, imports); validateErr != nil {
			l.fail(common.InPackage(args.Rel), "rust: %s: target %s: %v", manifestPath, target.name, validateErr)
			continue
		}
		used := importedCrates(imports, includeDev)
		addMacroDeps(used, imports, manifest, includeDev)
		if used[askamaCrate] {
			if askamaErr := addAskamaTemplates(args.Config, args.Rel, r); askamaErr != nil {
				l.fail(common.InPackage(args.Rel), "rust: %v", askamaErr)
				continue
			}
		}
		listed := existingDeps(args, defaults, r)
		pending := maps.Clone(used)
		dropListedCrates(pending, args.File, listed, manifest, owned)
		crateLabels := exactCrateLabels(manifest, includeDev, pending, libNameImports(args.Config, manifest, pending, includeDev), hub.repo, locked, false)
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
		switch target.kind {
		case binaryKind:
			r.SetPrivateAttr(cargoNameAttr, target.logical)
		case testKind:
			use := binariesUsedIn(tree)
			if use.packageName {
				use.names = append(use.names, manifest.packageName)
				setRustcEnv(r, packageNameEnv, manifest.packageName)
			}
			r.SetPrivateAttr(usedBinariesAttr, use)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, resultImports)
		if manifest.devVariant && target.kind == libraryKind && isLibraryKind(r.Kind()) {
			libNames := libNameImports(args.Config, manifest, pending, includeDev)
			libs = append(libs, devLibrary{name: r.Name(), setCargo: func(v *rule.Rule) {
				setCargoAttrs(v, manifest, includeDev, pending, libNames, owned, crateLabels != nil)
			}})
		}
		if wantsUnitTest(args, target, r, tree) {
			var testName string
			switch target.kind {
			case exampleKind:
				testName = common.UnitTestName(target.name)
			case binaryKind:
				testName = common.UnitTestName(common.BinaryName(target.name))
			default:
				testName = common.UnitTestName(target.crate())
			}
			selfContained := splitTests || manifest.devVariant && target.kind != libraryKind
			t := unitTestRule(testName, target.name, target.crate(), root, tree, args.Rel, selfContained)
			setInitialAttrs(args, t, defaults)
			testUsed := importedCrates(imports, true)
			addMacroDeps(testUsed, imports, manifest, true)
			dropListedCrates(testUsed, args.File, listed, manifest, owned)
			if args.File != nil {
				if old := matchingRule(args.File.Rules, t); old != nil {
					dropListedCrates(testUsed, args.File, old.Attr("deps"), manifest, owned)
				}
			}
			testLibNames := libNameImports(args.Config, manifest, testUsed, true)
			testLabels := exactCrateLabels(manifest, true, testUsed, testLibNames, hub.repo, locked, crateLabels != nil)
			testPolicy := setCargoAttrs(t, manifest, true, testUsed, testLibNames, owned, testLabels != nil)
			var testImports targetImports
			if selfContained {
				testImports = localCargoImports(args.Config, manifest, imports, true)
				if linksLib {
					testImports.linkLib(lib, libName)
				}
			} else {
				testImports = localCargoImports(args.Config, manifest, targetImports{test: imports.test, pathRefsTest: imports.pathRefsTest, shadowedTest: imports.shadowedTest, declared: imports.declared}, true)
				testImports.dropMirrorPathsOf(resultImports)
			}
			testImports.crateLabels = testLabels
			testImports.cargoDeps = testPolicy
			result.Gen = append(result.Gen, t)
			result.Imports = append(result.Imports, testImports)
		}
	}
	if manifest.build != nil && !manifest.build.disabled {
		l.emitBuildScript(args, manifestPath, manifest, defaults, hub.repo, locked, owned, existsSet, sources, owners, &result)
	}
	if common.FailedIn(l.errors, l.generating) {
		return language.GenerateResult{}
	}
	if len(result.Gen) == 0 {
		return l.finishCargo(args, walked, defaults, result, leftOut)
	}
	file := written
	if file == nil {
		file = rule.EmptyFile("", args.Rel)
	}
	dropsCall := make(map[*rule.Rule]bool)
	for i, r := range result.Gen {
		if imports, ok := result.Imports[i].(targetImports); ok && imports.cargoDeps.dropCall {
			dropsCall[r] = true
		}
	}
	result = l.finishCargo(args, walked, defaults, result, leftOut)
	dropStaleAliasesCall(file, result.Gen)
	followManifest(file, result.Gen, manifest)
	l.addDevVariants(args.Rel, &result, libs, manifest.testCfgs)
	replaceDevVariantDeps(written, result)
	use := crateDataUse(file, result.Gen, dropsCall)
	if hub.problem != nil {
		if len(use) > 0 || addsCrateLabels(file, result) {
			l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, hub.problem)
			return language.GenerateResult{}
		}
	} else if dep, name := replacedHubLabel(file, result.Gen, hub.repo, owned); dep != "" {
		l.fail(common.InPackage(args.Rel), "rust: //%s:%s: %q is in a select or a computed part of deps, and the crates of this package now come from @%s; change the label, or add \"# keep\" to it", args.Rel, name, dep, hub.repo)
		return language.GenerateResult{}
	}
	loadCratesHub(file, hub.repo, manifest.packageName, use)
	if args.File == nil {
		common.SetNewFileLoads(result.Gen, file.Loads)
	}
	return result
}

type leftOutCrate struct {
	root   string
	kinds  map[string]rule.KindInfo
	names  []string
	notice string
}

func (c leftOutCrate) isRootOf(pkg string, r *rule.Rule) bool {
	_, matches := c.kinds[r.Kind()]
	return matches && hasCrateRoot(pkg, r, c.root)
}

func (c leftOutCrate) wantsByHand(pkg string, r *rule.Rule) bool {
	return len(c.names) == 0 && c.isRootOf(pkg, r)
}

func (c leftOutCrate) usedToGenerate(pkg string, r *rule.Rule) bool {
	return slices.Contains(c.names, r.Name()) && c.isRootOf(pkg, r)
}

func (l *rustLang) finishCargo(args language.GenerateArgs, walked []string, defaults crateDefaults, result language.GenerateResult, leftOut []leftOutCrate) language.GenerateResult {
	result = l.finishCrates(args, walked, defaults, result, leftOut)
	if len(l.errors) > 0 {
		return result
	}
	replaced := make(map[string]bool)
	for _, r := range slices.Concat(result.Gen, result.Empty) {
		replaced[r.Name()] = true
	}
	left := common.WithoutRules(args, func(r *rule.Rule) bool { return replaced[r.Name()] })
	for _, crate := range leftOut {
		if !common.Lists(left.File, crate.kinds, func(src string) bool { return src == crate.root }) {
			common.NoticeSkippedFile(path.Join(args.Rel, crate.root), crate.notice)
		}
	}
	return result
}

func addsCrateLabels(f *rule.File, result language.GenerateResult) bool {
	for i, r := range result.Gen {
		if imports, ok := result.Imports[i].(targetImports); ok && len(imports.crateLabels) > 0 {
			if prior := matchingRule(f.Rules, r); prior == nil || !keptAttr(prior, "deps") {
				return true
			}
		}
	}
	return false
}

// replacedHubLabel finds a label into a hub that the package no longer uses, in a part of deps that Gazelle cannot rewrite.
func replacedHubLabel(f *rule.File, gen []*rule.Rule, repo string, owned hubCrates) (dep, name string) {
	for _, r := range gen {
		prior := matchingRule(f.Rules, r)
		if prior == nil || keptAttr(prior, "deps") {
			continue
		}
		hand := splitDeps(f, prior.Attr("deps"))
		for _, part := range slices.Concat(hand.rest, hand.selects) {
			kept := make(map[bzl.Expr]bool)
			bzl.Walk(part, func(e bzl.Expr, parents []bzl.Expr) {
				kept[e] = rule.ShouldKeep(e) || slices.ContainsFunc(parents, func(parent bzl.Expr) bool { return rule.ShouldKeep(parent) })
			})
			items, _ := common.ReadItems(f, part)
			for _, item := range items {
				if !kept[item] && !owned.stays(item) && !strings.HasPrefix(item.Value, "@"+repo+"//") {
					return item.Value, prior.Name()
				}
			}
		}
	}
	return "", ""
}

// crateDataHub reports the hub of a per-package data.bzl load or a legacy root defs.bzl load.
func crateDataHub(load *rule.Load) (string, bool) {
	repo, rest, ok := strings.Cut(strings.TrimPrefix(load.Name(), "@"), "//")
	if !ok || repo == "" || !strings.HasPrefix(load.Name(), "@") || !slices.ContainsFunc(load.Symbols(), func(symbol string) bool { return symbol == "aliases" || symbol == "all_crate_deps" }) {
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
		for _, stmt := range f.File.Stmt {
			if assign, ok := stmt.(*bzl.AssignExpr); ok {
				markHubCalls(assign.RHS, use)
			}
		}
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
		if prior == nil || prior.ShouldKeep() || prior.Kind() != r.Kind() || r.Attr("crate_root") == nil && r.Attr("crate") == nil {
			continue
		}
		followDescription(prior, r)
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
			if id, idOK := call.X.(*bzl.Ident); idOK && (id.Name == "aliases" || id.Name == "all_crate_deps") {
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

func wantsUnitTest(args language.GenerateArgs, target cargoTarget, crate *rule.Rule, tree map[string]*FileFacts) bool {
	if target.kind == testKind || target.kind == benchKind {
		return false
	}
	if target.kind == exampleKind && !target.exampleTest {
		return false
	}
	return needsUnitTest(args, crate, tree)
}

func (l *rustLang) emitBuildScript(args language.GenerateArgs, manifestPath string, manifest *cargoManifest, defaults crateDefaults, hub string, locked lockedCrates, owned hubCrates, existsSet map[string]bool, sources *crateSources, owners map[string]sourceOwner, result *language.GenerateResult) {
	scriptName, err := BuildScriptName(manifest.packageName)
	if err != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: %v", manifestPath, err)
		return
	}
	root := path.Join(args.Rel, manifest.build.path)
	if common.Excluded(args.Config, root) {
		if script := existingRuleForRoot(args.File, scriptKind, manifest.build.path); script != nil && common.IsFile(args.Config, root) {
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
	if claimErr := claimSources(owners, scriptName, false, map[string]*FileFacts{root: tree[root]}); claimErr != nil {
		l.fail(common.InPackage(args.Rel), "%v", claimErr)
		return
	}
	imports := importsForEdition(tree, manifest.edition, root)
	if validateErr := validateBuildImports(args.Config, manifest, imports); validateErr != nil {
		l.fail(common.InPackage(args.Rel), "rust: %s: build script: %v", manifestPath, validateErr)
		return
	}
	r := crateRule(scriptKind, scriptName, scriptName, root, tree, args.Rel, false)
	r.SetAttr("edition", manifest.edition)
	r.SetAttr("pkg_name", manifest.packageName)
	manifest.defaults().setFeatures(r)
	manifest.defaults().setVersion(r)
	manifest.defaults().setDescription(r)
	r.SetAttr("use_cc_toolchain", 1)
	r.SetAttr("use_default_shell_env", 0)
	scriptDeps := *manifest
	scriptDeps.normalDeps, scriptDeps.devDeps = manifest.buildDeps, nil
	used := importedCrates(imports, true)
	addMacroDeps(used, imports, &scriptDeps, false)
	dropListedCrates(used, args.File, existingDeps(args, defaults, r), &scriptDeps, owned)
	libNames := libNameImports(args.Config, &scriptDeps, used, false)
	crateLabels := exactCrateLabels(&scriptDeps, false, used, libNames, hub, locked, false)
	picked, _, _ := externalDepsUsed(&scriptDeps, false, used, libNames)
	setScriptAttrs(r, manifest, owned, len(picked) == 0, crateLabels != nil)
	linkScript(result.Imports, scriptName)
	scriptImports := localCargoBuildImports(args.Config, manifest, imports)
	scriptImports.crateLabels = crateLabels
	scriptImports.cargoDeps = cargoDeps{owned: owned, dropCall: len(picked) == 0 || crateLabels != nil, pathDeps: pathDepsByScope(manifest)}
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, scriptImports)
}

func linkScript(imports []any, name string) {
	for i, raw := range imports {
		if current, ok := raw.(targetImports); ok {
			current.scriptDep = name
			imports[i] = current
		}
	}
}

func withHiddenTestRoots(args language.GenerateArgs, files []string) (map[string]bool, error) {
	known := setOf(files)
	tests := path.Join(args.Rel, cargoRootDirs[testKind])
	if !common.IsPackage(args.Config, tests) {
		return known, nil
	}
	hidden, err := sourceFiles(args.Config, tests, func(func(string) bool) bool { return false })
	if err != nil {
		return nil, err
	}
	for _, file := range hidden {
		if path.Base(file) == "main.rs" && path.Dir(path.Dir(file)) == tests {
			known[file] = true
		}
	}
	return known, nil
}

func inNestedPackage(c *config.Config, rel, name string) bool {
	nested := false
	for dir := range common.Parents(name) {
		if dir == rel {
			return nested && common.IsFile(c, name)
		}
		nested = nested || common.IsPackage(c, dir)
	}
	return false
}

func noticeNestedTarget(c *config.Config, root, name string) {
	pkg := ""
	for dir := range common.Parents(root) {
		if common.IsPackage(c, dir) {
			pkg = dir
			break
		}
	}
	inPackage := strings.TrimPrefix(root, pkg+"/")
	if common.Lists(common.BuildFile(c, pkg), rustKinds, func(src string) bool { return src == inPackage }) {
		return
	}
	written := "//" + pkg + ":" + inPackage
	for outer := range common.Parents(pkg) {
		if file := common.BuildFile(c, outer); file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
			_, managed := rustKinds[r.Kind()]
			return managed && slices.Contains(r.AttrStrings("srcs"), written)
		}) {
			return
		}
	}
	common.NoticeSkippedFile(root, fmt.Sprintf("is in no target: it is the root of the Cargo target %[1]s, but %[2]s has its own build file; move the file, move what needs that build file into a folder below %[2]s, or write the target there by hand", name, pkg))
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

func yieldBinaries(args, left language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	yielded := make(map[*rule.Rule]bool)
	claimants := generatedClaims(args.Rel, result.Gen)
	runsOther := runsOther(args)
	settled := make(map[string]bool)
	for _, r := range result.Gen {
		if r.Kind() == binaryKind && runsOther(r) == nil {
			settled[r.Name()] = true
		}
	}
	contested := make(map[string]bool)
	for i, r := range result.Gen {
		if r.Kind() == binaryKind {
			if holder := runsOther(r); holder != nil && settled[r.Name()] {
				contested[claimants[i].Source] = true
			} else {
				claimants[i].Holder = holder
			}
			claimants[i].Sole = true
			claimants[i].Yield = func() { yielded[r] = true }
		}
	}
	subjects := testSubjects(result.Gen)
	for test, subject := range subjects {
		claimants[slices.Index(result.Gen, subject)].Test = test
	}
	settledFirst := func(a, b common.Claimant) int {
		switch {
		case contested[a.Source] == contested[b.Source]:
			return 0
		case contested[b.Source]:
			return -1
		}
		return 1
	}
	slices.SortStableFunc(claimants, settledFirst)
	common.YieldClaims(left, languageName, claimants)
	kept := language.GenerateResult{Empty: result.Empty}
	for i, r := range result.Gen {
		if yielded[r] || yielded[subjects[r]] {
			continue
		}
		kept.Gen = append(kept.Gen, r)
		kept.Imports = append(kept.Imports, result.Imports[i])
	}
	return kept
}

func checkDerivedNames(args language.GenerateArgs, gen []*rule.Rule) error {
	runsOther := runsOther(args)
	for _, r := range gen {
		if runsOther(r) != nil {
			return &common.CollisionError{Name: r.Name(), Claimants: []string{path.Join(args.Rel, r.AttrString("crate_root")), "handwritten:" + r.Kind() + ":" + r.Name()}}
		}
	}
	return nil
}

func runsOther(args language.GenerateArgs) func(*rule.Rule) *rule.Rule {
	consumesGenerated := common.ConsumesGenerated(args)
	return func(r *rule.Rule) *rule.Rule {
		existing := common.ExistingRule(args.File, r.Kind(), r.Name())
		if r.PrivateAttr(derivedNameAttr) == nil || existing == nil || existing.ShouldKeep() {
			return nil
		}
		root := r.AttrString("crate_root")
		other, _ := common.LocalSource(args.Rel, effectiveCrateRoot(existing))
		if other == root || slices.Contains(common.LocalSources(args.File, existing, "srcs"), root) {
			return nil
		}
		onDisk := common.IsFile(args.Config, path.Join(args.Rel, other)) || other == "" && common.HasSourceOnDisk(args, existing)
		if onDisk || consumesGenerated(existing) {
			return existing
		}
		return nil
	}
}

func withoutStale(args language.GenerateArgs, files []string, defaults crateDefaults, names adoption, gen []*rule.Rule) language.GenerateArgs {
	desired, stays := ruleKeys(gen), remainingRules(args, files, defaults, names, gen, gen)
	return common.WithoutRules(args, func(r *rule.Rule) bool {
		_, owned := rustKinds[r.Kind()]
		return owned && !desired[ruleKey(r)] && !stays(r)
	})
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
	concat := depsConcatExpr{policy: cargoDeps{owned: c.owned, dropCall: c.dropsHandCall(), cratesOnly: c.call.cratesOnly}}
	if !c.dropsHandCall() && !c.unused {
		concat.base = c.BzlExpr()
	}
	return concat.Merge(other)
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

type depsConcatExpr struct {
	base      bzl.Expr
	rest      []bzl.Expr
	extra     []string
	android   []string
	platform  map[string][]string
	selects   []bzl.Expr
	multiLine bool
	policy    cargoDeps
	comments  map[string]bzl.Comments
}

func (c depsConcatExpr) items(deps []string) []bzl.Expr {
	items := make([]bzl.Expr, len(deps))
	for i, dep := range deps {
		items[i] = &bzl.StringExpr{Value: dep, Comments: c.comments[dep]}
	}
	return items
}

func (c depsConcatExpr) BzlExpr() bzl.Expr {
	var out bzl.Expr = c.base
	for _, part := range c.rest {
		out = common.Plus(out, part)
	}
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
		out = common.Plus(out, &bzl.ListExpr{List: c.items(c.extra), ForceMultiLine: c.multiLine})
	}
	for _, k := range slices.Sorted(maps.Keys(gates)) {
		items := c.items(gates[k])
		var entries []*bzl.KeyValueExpr
		for key := range strings.SplitSeq(k, ",") {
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
	from := c.policy.from
	hand := splitDeps(c.policy.file, other)
	items := slices.Clone(hand.items)
	fixed := labelSet(from, hand.restItems)
	maps.Copy(fixed, c.policy.pathDepsIn(hand.callsInRest))
	for _, sel := range hand.selects {
		inSelect, _ := common.ReadItems(c.policy.file, sel)
		items = append(items, inSelect...)
		loose := looseItems(sel)
		maps.Copy(fixed, labelSet(from, slices.DeleteFunc(inSelect, func(item *bzl.StringExpr) bool { return loose[item] })))
	}
	kept := labelSet(from, slices.DeleteFunc(slices.Clone(hand.items), func(item *bzl.StringExpr) bool { return !rule.ShouldKeep(item) }))
	written := common.NewWrittenLabels(from, items)
	if len(hand.callsInRest) > 0 {
		c.extra = c.policy.owned.without(c.extra)
		if hand.call == nil {
			c.base = nil
		}
	}
	missingCall := len(hand.unread) > 0 && hand.call == nil && c.base != nil
	if len(hand.unread) > 0 {
		c = c.onlyKnown(hand, func(dep string) bool { return written.Has(dep) || fixed[common.CanonicalLabel(from, dep)] })
	}
	merged := depsConcatExpr{base: c.base, rest: hand.rest, comments: make(map[string]bzl.Comments)}
	listed := make(map[label.Label]bool)
	gated := make(map[label.Label]bool)
	spell := func(deps []string, targets map[label.Label]bool) []string {
		spelled := make([]string, len(deps))
		for i, dep := range deps {
			item := written.Item(dep)
			spelled[i] = item.Value
			merged.comments[item.Value] = item.Comments
			targets[common.CanonicalLabel(from, dep)] = true
		}
		slices.Sort(spelled)
		return spelled
	}
	in := func(sets ...map[label.Label]bool) func(string) bool {
		return func(dep string) bool {
			target := common.CanonicalLabel(from, dep)
			return slices.ContainsFunc(sets, func(set map[label.Label]bool) bool { return set[target] })
		}
	}
	gate := func(deps []string) []string {
		return spell(slices.DeleteFunc(slices.Clone(deps), in(fixed, kept)), gated)
	}
	merged.android = gate(c.android)
	merged.platform = make(map[string][]string, len(c.platform))
	for constraint, deps := range c.platform {
		merged.platform[constraint] = gate(deps)
	}
	for _, sel := range hand.selects {
		if left := dropFromSelect(sel, func(dep string) bool { return in(gated)(dep) || c.policy.removed != nil && c.policy.removed(dep) }); left != nil {
			merged.selects = append(merged.selects, left)
		}
	}
	extra := spell(c.extra, listed)
	if merged.base == nil && !c.policy.dropCall {
		merged.base = hand.call
		if c.policy.cratesOnly && len(listed)+len(gated) > 0 {
			merged.base = withCratesOnly(hand.call)
		}
	}
	for _, item := range hand.items {
		if !in(listed)(item.Value) && (missingCall || c.policy.owned.stays(item)) && !c.policy.gone(item) && !slices.Contains(c.policy.replaced, item.Value) {
			extra = append(extra, spell([]string{item.Value}, listed)...)
		}
	}
	slices.Sort(extra)
	elsewhere := in(gated, fixed, common.ExprLabels(from, merged.selects...))
	merged.extra = slices.DeleteFunc(extra, func(dep string) bool { return elsewhere(dep) && !in(kept)(dep) })
	merged.multiLine = len(merged.extra) > 0 && hand.multiLine
	return merged.BzlExpr()
}

func (c depsConcatExpr) onlyKnown(hand handDeps, known func(string) bool) depsConcatExpr {
	var missing []string
	only := func(deps []string) []string {
		var out []string
		for _, dep := range deps {
			if known(dep) {
				out = append(out, dep)
			} else {
				missing = append(missing, dep)
			}
		}
		return out
	}
	if c.base != nil && hand.call == nil {
		missing = append(missing, bzl.FormatString(c.base))
		c.base = nil
	}
	c.extra, c.android = only(c.extra), only(c.android)
	platform := make(map[string][]string, len(c.platform))
	for _, constraint := range slices.Sorted(maps.Keys(c.platform)) {
		platform[constraint] = only(c.platform[constraint])
	}
	c.platform = platform
	slices.Sort(missing)
	common.NoticeUnread(c.policy.from, "deps", hand.unread, slices.Compact(missing))
	return c
}

type handDeps struct {
	items       []*bzl.StringExpr
	multiLine   bool
	selects     []bzl.Expr
	call        bzl.Expr
	rest        []bzl.Expr
	restItems   []*bzl.StringExpr
	callsInRest []bzl.Expr
	unread      []bzl.Expr
}

func splitDeps(file *rule.File, e bzl.Expr) handDeps {
	var hand handDeps
	for _, part := range common.Addends(e) {
		list, listed := part.(*bzl.ListExpr)
		call, called := part.(*bzl.CallExpr)
		switch {
		case listed && len(common.ListStrings(list)) == len(list.List):
			hand.items = append(hand.items, common.ListStrings(list)...)
			hand.multiLine = hand.multiLine || list.ForceMultiLine
		case called && common.IsSelect(call):
			hand.selects = append(hand.selects, part)
		case isCrateDepsCall(part):
			if hand.call == nil {
				hand.call = part
			}
		default:
			hand.rest = append(hand.rest, part)
			items, unread := common.ReadItems(file, part)
			hand.restItems = append(hand.restItems, items...)
			hand.unread = append(hand.unread, unread...)
		}
	}
	var unread []bzl.Expr
	for _, part := range hand.unread {
		if isCrateDepsCall(part) {
			hand.callsInRest = append(hand.callsInRest, part)
		} else {
			unread = append(unread, part)
		}
	}
	hand.unread = unread
	return hand
}

// fixedLabels returns the labels that stay where the user wrote them: in a select or in a computed part.
func (h handDeps) fixedLabels(file *rule.File) []string {
	items := slices.Clone(h.restItems)
	for _, sel := range h.selects {
		inSelect, _ := common.ReadItems(file, sel)
		items = append(items, inSelect...)
	}
	labels := make([]string, len(items))
	for i, item := range items {
		labels[i] = item.Value
	}
	return labels
}

func isCrateDepsCall(e bzl.Expr) bool {
	call, ok := e.(*bzl.CallExpr)
	if !ok {
		return false
	}
	id, ok := call.X.(*bzl.Ident)
	return ok && id.Name == "all_crate_deps"
}

// cratesOfCalls returns the crates that calls of crate_deps, which rules_rs writes into each hub, name.
func cratesOfCalls(parts []bzl.Expr) map[string]bool {
	crates := make(map[string]bool)
	for _, part := range parts {
		call, ok := part.(*bzl.CallExpr)
		if !ok || len(call.List) == 0 {
			continue
		}
		if id, named := call.X.(*bzl.Ident); !named || id.Name != "crate_deps" {
			continue
		}
		for _, name := range common.ListStrings(call.List[0]) {
			crates[crateNameEscaper.Replace(name.Value)] = true
		}
	}
	return crates
}

func labelSet(from label.Label, items []*bzl.StringExpr) map[label.Label]bool {
	labels := make(map[label.Label]bool, len(items))
	for _, item := range items {
		labels[common.CanonicalLabel(from, item.Value)] = true
	}
	return labels
}

func rewriteLooseLists(sel bzl.Expr, rewrite func(*bzl.ListExpr) *bzl.ListExpr) bzl.Expr {
	if rule.ShouldKeep(sel) {
		return sel
	}
	loose := func(e bzl.Expr) bzl.Expr {
		if list, ok := e.(*bzl.ListExpr); ok && !rule.ShouldKeep(list) {
			return rewrite(list)
		}
		return e
	}
	call := *common.MustAs[*bzl.CallExpr](sel)
	call.List = slices.Clone(call.List)
	for i, arg := range call.List {
		dict, ok := arg.(*bzl.DictExpr)
		if !ok {
			call.List[i] = loose(arg)
			continue
		}
		if rule.ShouldKeep(dict) {
			continue
		}
		branches := *dict
		branches.List = slices.Clone(dict.List)
		for j, branch := range branches.List {
			if !rule.ShouldKeep(branch) && !rule.ShouldKeep(branch.Key) {
				pruned := *branch
				pruned.Value = loose(branch.Value)
				branches.List[j] = &pruned
			}
		}
		call.List[i] = &branches
	}
	return &call
}

func looseItems(sel bzl.Expr) map[*bzl.StringExpr]bool {
	loose := make(map[*bzl.StringExpr]bool)
	rewriteLooseLists(sel, func(list *bzl.ListExpr) *bzl.ListExpr {
		for _, item := range common.ListStrings(list) {
			loose[item] = !rule.ShouldKeep(item)
		}
		return list
	})
	return loose
}

func (d cargoDeps) gone(item *bzl.StringExpr) bool {
	return d.removed != nil && !rule.ShouldKeep(item) && d.removed(item.Value)
}

func dropFromSelect(sel bzl.Expr, drop func(string) bool) (left bzl.Expr) {
	emptied := false
	left = rewriteLooseLists(sel, func(list *bzl.ListExpr) *bzl.ListExpr {
		pruned := *list
		pruned.List = slices.DeleteFunc(slices.Clone(list.List), func(item bzl.Expr) bool {
			s, ok := item.(*bzl.StringExpr)
			return ok && !rule.ShouldKeep(s) && drop(s.Value)
		})
		emptied = emptied || len(pruned.List) < len(list.List)
		return &pruned
	})
	kept := false
	bzl.Walk(left, func(e bzl.Expr, _ []bzl.Expr) { kept = kept || rule.ShouldKeep(e) })
	items, unread := common.ReadItems(nil, left)
	if emptied && !kept && len(items) == 0 && len(unread) == 0 {
		return nil
	}
	return left
}

const cratesOnlyArg = "cargo_only"

type cargoCallExpr struct {
	name         string
	includeDev   bool
	includeBuild bool
	cratesOnly   bool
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
	call := &bzl.CallExpr{X: &bzl.Ident{Name: c.name}, List: args}
	if c.cratesOnly {
		return withCratesOnly(call)
	}
	return call
}

func callArg(call *bzl.CallExpr, name string) bzl.Expr {
	for _, arg := range call.List {
		if assign, named := arg.(*bzl.AssignExpr); named {
			if id, isIdent := assign.LHS.(*bzl.Ident); isIdent && id.Name == name {
				return assign.RHS
			}
		}
	}
	return nil
}

func callTurnsOn(call *bzl.CallExpr, name string) bool {
	id, ok := callArg(call, name).(*bzl.Ident)
	return ok && id.Name == "True"
}

func withCratesOnly(e bzl.Expr) bzl.Expr {
	call, ok := e.(*bzl.CallExpr)
	if !ok || callArg(call, cratesOnlyArg) != nil {
		return e
	}
	only := *call
	only.List = append(slices.Clone(call.List), &bzl.AssignExpr{LHS: &bzl.Ident{Name: cratesOnlyArg}, Op: "=", RHS: &bzl.Ident{Name: "True"}})
	return &only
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
			if common.IsPackage(c, name) {
				return fs.SkipDir
			}
		}
		if !strings.HasSuffix(entry.Name(), ".rs") || entry.IsDir() {
			return nil
		}
		if checkErr := checkRegular(c, name, entry); checkErr != nil {
			if lists(func(src string) bool { return src == relativeTo(rel, name) }) {
				return checkErr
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

func needsUnitTest(args language.GenerateArgs, crate *rule.Rule, tree map[string]*FileFacts) bool {
	return hasUnitTests(tree) || mayHoldTests(tree) && hasUnitTestRule(args, crate)
}

func hasUnitTestRule(args language.GenerateArgs, crate *rule.Rule) bool {
	if args.File == nil {
		return false
	}
	root := crate.AttrString("crate_root")
	return slices.ContainsFunc(args.File.Rules, func(test *rule.Rule) bool {
		if test.Kind() != testKind {
			return false
		}
		if hasCrateRoot(args.Rel, test, root) {
			return true
		}
		name, ok := common.SiblingName(args.Config, args.Rel, test.AttrString("crate"))
		if !ok {
			return false
		}
		at := slices.IndexFunc(args.File.Rules, func(existing *rule.Rule) bool { return existing.Name() == name })
		if at < 0 {
			return name == crate.Name()
		}
		tested := args.File.Rules[at]
		return hasCrateRoot(args.Rel, tested, root) ||
			name == crate.Name() && tested.Kind() == crate.Kind() && lacksCrateRoot(args, tested)
	})
}

func lacksCrateRoot(args language.GenerateArgs, r *rule.Rule) bool {
	root := effectiveCrateRoot(r)
	if root == "" {
		return true
	}
	name, local := common.LocalSource(args.Rel, root)
	if !local {
		return false
	}
	_, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(name)))
	return errors.Is(err, fs.ErrNotExist) || errors.Is(err, syscall.ENOTDIR)
}

func packageRelative(pkg, file string) string {
	return strings.TrimPrefix(file, strings.TrimSuffix(pkg, "/")+"/")
}

func hasUnitTests(tree map[string]*FileFacts) bool {
	for _, facts := range tree {
		if facts.HasTests || facts.CfgTest && facts.HasExpansion {
			return true
		}
	}
	return false
}

func mayHoldTests(tree map[string]*FileFacts) bool {
	for _, facts := range tree {
		if facts.HasTests || facts.HasExpansion {
			return true
		}
	}
	return false
}

const (
	unitTestOfAttr  = "dx_unit_test_of"
	derivedNameAttr = "dx_derived_name"

	cargoBinariesAttr = "cargo_binaries"
	cargoNameAttr     = "dx_cargo_name"
	usedBinariesAttr  = "dx_used_binaries"
	testedPackageAttr = "dx_tested_package"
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
		srcs = append(srcs, packageRelative(pkg, source))
	}
	sort.Strings(srcs)
	r.SetAttr("srcs", common.KeepSelects(label.New("", pkg, name), srcs))
	r.SetAttr("crate_root", packageRelative(pkg, root))
	r.SetAttr("crate_name", crateName)
	r.SetPrivateAttr(includesAttr, includedFiles(tree, pkg, func(testOnly bool) bool { return kind == testKind || !testOnly }))
	if kind != scriptKind {
		setManifestUse(r, tree, kind == testKind || kind == benchmarkKind)
	}
	if kind == testKind {
		allowEmptyWhenGated(r, tree[root])
	}
	return r
}

func allowEmptyWhenGated(test *rule.Rule, root *FileFacts) {
	if root != nil && root.Gated {
		test.SetAttr("allow_empty", true)
	}
}

type crateDefaults struct {
	edition      string
	features     []string
	testFeatures []string
	version      string
	description  string
}

const (
	packageNameEnv        = "CARGO_PKG_NAME"
	packageDescriptionEnv = "CARGO_PKG_DESCRIPTION"
	rustcEnvAttr          = "rustc_env"
)

func setRustcEnv(r *rule.Rule, key, value string) {
	entry := &bzl.KeyValueExpr{Key: &bzl.StringExpr{Value: key}, Value: &bzl.StringExpr{Value: value}}
	env := &bzl.DictExpr{ForceMultiLine: true}
	if old, ok := r.Attr(rustcEnvAttr).(*bzl.DictExpr); ok {
		env.List = slices.DeleteFunc(slices.Clone(old.List), func(kv *bzl.KeyValueExpr) bool { return dictKey(kv) == key })
	}
	env.List = append(env.List, entry)
	slices.SortFunc(env.List, func(a, b *bzl.KeyValueExpr) int { return strings.Compare(dictKey(a), dictKey(b)) })
	r.SetAttr(rustcEnvAttr, env)
}

func rustcEnvValue(r *rule.Rule, key string) bzl.Expr {
	if env, ok := r.Attr(rustcEnvAttr).(*bzl.DictExpr); ok {
		for _, kv := range env.List {
			if dictKey(kv) == key {
				return kv.Value
			}
		}
	}
	return nil
}

func deleteRustcEnv(r *rule.Rule, key string) {
	old, ok := r.Attr(rustcEnvAttr).(*bzl.DictExpr)
	if !ok {
		return
	}
	env := *old
	env.List = slices.DeleteFunc(slices.Clone(old.List), func(kv *bzl.KeyValueExpr) bool { return dictKey(kv) == key })
	if len(env.List) == 0 {
		r.DelAttr(rustcEnvAttr)
		return
	}
	r.SetAttr(rustcEnvAttr, &env)
}

func dictKey(kv *bzl.KeyValueExpr) string {
	if text, ok := kv.Key.(*bzl.StringExpr); ok {
		return text.Value
	}
	return ""
}

func followDescription(prior, generated *rule.Rule) {
	env, ok := generated.Attr(rustcEnvAttr).(*bzl.DictExpr)
	if !ok || prior.Attr(rustcEnvAttr) == nil || keptAttr(prior, rustcEnvAttr) {
		return
	}
	if _, plain := prior.Attr(rustcEnvAttr).(*bzl.DictExpr); !plain {
		return
	}
	for _, kv := range env.List {
		if value, text := kv.Value.(*bzl.StringExpr); text && dictKey(kv) == packageDescriptionEnv {
			setRustcEnv(prior, packageDescriptionEnv, value.Value)
		}
	}
}

func (d crateDefaults) setVersion(r *rule.Rule) {
	if d.version != "" && d.version != "0.0.0" {
		r.SetAttr("version", d.version)
	}
}

func (d crateDefaults) setDescription(r *rule.Rule) {
	if d.description != "" {
		setRustcEnv(r, packageDescriptionEnv, d.description)
	}
}

func setInitialAttrs(args language.GenerateArgs, r *rule.Rule, defaults crateDefaults) {
	if isLibraryKind(r.Kind()) && common.ShouldSetVisibility(args) {
		r.SetAttr("visibility", []string{"//visibility:public"})
	}
	if r.Attr("crate_root") != nil && (defaults.edition != rulesDxEdition || r.Kind() == benchmarkKind) {
		r.SetAttr("edition", defaults.edition)
	}
	defaults.setVersion(r)
	if unitTestOf(r) == "" {
		defaults.setFeatures(r)
		defaults.setDescription(r)
	}
}

func (d crateDefaults) setFeatures(r *rule.Rule) {
	if len(d.features) > 0 {
		r.SetAttr("crate_features", d.features)
	}
}

func (d crateDefaults) setTestDescription(gen []*rule.Rule) {
	for _, t := range gen {
		if unitTestOf(t) != "" && t.Attr("crate") == nil && t.Attr(rustcEnvAttr) == nil {
			d.setDescription(t)
		}
	}
}

func (d crateDefaults) devOnlyFeatures() []string {
	return slices.DeleteFunc(slices.Clone(d.testFeatures), func(feature string) bool { return slices.Contains(d.features, feature) })
}

func (d crateDefaults) setTestFeatures(file *rule.File, gen []*rule.Rule) {
	if len(d.testFeatures) == 0 {
		return
	}
	extra := d.devOnlyFeatures()
	for _, t := range gen {
		of := unitTestOf(t)
		if of == "" || t.Attr("crate_features") != nil {
			continue
		}
		d.setFeatures(t)
		if file != nil {
			for _, crate := range file.Rules {
				if features := crate.Attr("crate_features"); crate.Name() == of && features != nil {
					t.SetAttr("crate_features", features)
				}
			}
		}
		addFeatures(t, extra)
	}
}

func addFeatures(t *rule.Rule, extra []string) {
	written := t.AttrStrings("crate_features")
	if len(extra) == 0 || written == nil && t.Attr("crate_features") != nil {
		return
	}
	features := slices.Concat(written, extra)
	slices.Sort(features)
	t.SetAttr("crate_features", slices.Compact(features))
}

func unitTestRule(name, of, crateName, root string, tree map[string]*FileFacts, pkg string, selfContained bool) *rule.Rule {
	var t *rule.Rule
	if selfContained {
		t = crateRule(testKind, name, crateName, root, tree, pkg, false)
	} else {
		t = rule.NewRule(testKind, name)
		t.SetAttr("crate", ":"+of)
		t.SetPrivateAttr(includesAttr, includedFiles(tree, pkg, func(testOnly bool) bool { return testOnly }))
		setManifestUse(t, tree, true)
		allowEmptyWhenGated(t, tree[root])
	}
	t.SetPrivateAttr(unitTestOfAttr, of)
	return t
}

func setTestData(args language.GenerateArgs, gen []*rule.Rule) error {
	var patterns []string
	for _, dir := range common.RustTestDataDirs {
		found, err := common.HasTestData(args.Dir, dir)
		if err != nil {
			return err
		}
		if found {
			patterns = append(patterns, dir+"/**")
		}
	}
	var generated bzl.Expr
	if len(patterns) > 0 {
		generated = rule.ExprFromValue(rule.GlobValue{Patterns: patterns, AllowEmpty: true})
	}
	for _, r := range gen {
		if r.Kind() != testKind && r.Kind() != benchmarkKind {
			continue
		}
		var old *rule.Rule
		if args.File != nil {
			old = matchingRule(args.File.Rules, r)
		}
		common.SetOwnedAttr(r, old, "data", generated, common.IsRustTestData)
	}
	return nil
}

func binariesUsedIn(tree map[string]*FileFacts) binaryUse {
	var use binaryUse
	for _, facts := range tree {
		use.add(facts.Binaries)
	}
	return use
}

func unitTestOf(r *rule.Rule) string {
	if r.Kind() != testKind {
		return ""
	}
	of := common.As[string](r.PrivateAttr(unitTestOfAttr))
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
			if name := usedName(use); name != "" && !companionReexport(use.Path, name) {
				declare(file, use.Scope, name)
			}
		}
	}
	if edition != "2015" {
		importSuperGlobs(tree, scopes)
	}
	macros := make(map[string]bool)
	for _, facts := range tree {
		for _, name := range facts.Macros {
			macros[name] = true
		}
	}
	for file, facts := range tree {
		for _, use := range facts.Uses {
			root := useRoot(use.Path)
			if macros[use.Path] || scopes[file+"\x00"+use.Scope][root] {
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
	shadowed := [2]map[string]bool{{}, {}}
	declared := make(map[string]bool)
	var macroRefs []string
	for _, facts := range tree {
		macroRefs = append(macroRefs, facts.MacroRefs...)
		names := fileNames(facts)
		maps.Copy(declared, names)
		for _, ref := range facts.PathRefs {
			switch {
			case !pathRefCandidate(ref.Path):
			case names[ref.Path]:
				addImport(shadowed, ref.Path, ref.CfgTest)
			default:
				addImport(refs, ref.Path, ref.CfgTest)
			}
		}
	}
	if slices.ContainsFunc(slices.Collect(maps.Values(tree)), func(facts *FileFacts) bool { return facts.TestFeature }) {
		for _, found := range slices.Concat(sets[:], refs[:], shadowed[:]) {
			delete(found, testCrate)
		}
	}
	for derive, runtime := range deriveRuntimes {
		if sets[0][derive] || sets[1][derive] || refs[0][derive] || refs[1][derive] {
			macroRefs = append(macroRefs, runtime)
		}
	}
	result := targetImports{
		declared:     declared,
		macroRefs:    macroRefs,
		shadowedRefs: slices.Sorted(maps.Keys(shadowed[0])),
		shadowedTest: slices.Sorted(maps.Keys(shadowed[1])),
	}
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

var deriveRuntimes = map[string]string{
	"num_derive":   "num_traits",
	"serde_derive": "serde",
	"serde_repr":   "serde",
	"strum_macros": "strum",
}

func companionReexport(usePath, name string) bool {
	return strings.HasPrefix(useRoot(usePath), name+"_")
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
		if name := parts[len(parts)-1]; !companionReexport(use.Path, name) {
			names[name] = true
		}
	}
	return names
}

func pathRefCandidate(root string) bool {
	if builtinRoot(root) || primitiveTypes[root] {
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
	name := parts[len(parts)-1]
	// In "use quote::quote", the first name is the crate, not what this line brings in.
	if len(parts) < 2 || name == parts[0] {
		return ""
	}
	return name
}

func useRoot(raw string) string {
	return strings.Split(strings.TrimPrefix(raw, "::"), "::")[0]
}

const testCrate = "test"

func builtinRoot(root string) bool {
	return slices.Contains([]string{"", "crate", "self", "super", "std", "core", "alloc", "proc_macro"}, root)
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

func mergeStale(args language.GenerateArgs, files []string, defaults crateDefaults, names adoption, result language.GenerateResult) language.GenerateResult {
	if args.File == nil {
		return result
	}
	desired := ruleKeys(result.Gen)
	stays := remainingRules(args, files, defaults, names, result.Gen, result.Gen)
	missing, gone := absentSources(args)
	var removed []string
	for _, existing := range args.File.Rules {
		if _, owned := rustKinds[existing.Kind()]; !owned || common.HeldName(existing) || desired[ruleKey(existing)] {
			continue
		}
		if stays(existing) {
			if !lacksCrate(existing, missing) {
				dropSources(existing, gone)
			}
			continue
		}
		result.Empty = append(result.Empty, rule.NewRule(existing.Kind(), existing.Name()))
		if !existing.ShouldKeep() {
			removed = append(removed, ":"+existing.Name())
		}
	}
	dropRemoved(args.File, result, removed)
	return result
}

func dropRemoved(file *rule.File, result language.GenerateResult, removed []string) {
	for i, raw := range result.Imports {
		current, ok := raw.(targetImports)
		old := matchingRule(file.Rules, result.Gen[i])
		if !ok || old == nil {
			continue
		}
		for _, item := range common.ListStrings(old.Attr("deps")) {
			if slices.Contains(removed, item.Value) {
				current.cargoDeps.replaced = append(slices.Clip(current.cargoDeps.replaced), item.Value)
			}
		}
		result.Imports[i] = current
	}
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

func remainingRules(args language.GenerateArgs, files []string, defaults crateDefaults, names adoption, gen, settled []*rule.Rule) func(*rule.Rule) bool {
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
	taken := make(map[string]bool, len(settled))
	for _, r := range settled {
		taken[r.Name()] = true
	}
	handwritten := func(r *rule.Rule) bool {
		return !couldHaveGenerated(args, defaults, r, gen, r.AttrKeys()) || setsOwnCrate(args.File, r, gen)
	}
	entries := common.NewEntries(args, rustKinds)
	edited := func(r *rule.Rule) bool {
		return common.Commented(args.File, r) || !couldHaveGenerated(args, defaults, r, gen, entries.EditedAttrs(r))
	}
	var stays func(existing *rule.Rule, seen map[string]bool) bool
	stays = func(existing *rule.Rule, seen map[string]bool) bool {
		if common.HasComputedSources(existing) || names.rivals[existing] || consumesGenerated(existing) || entries.BuiltByMacro(existing) {
			return true
		}
		if !taken[existing.Name()] && slices.ContainsFunc(names.leftOut, func(crate leftOutCrate) bool { return crate.wantsByHand(args.Rel, existing) }) {
			return true
		}
		if slices.ContainsFunc(names.leftOut, func(crate leftOutCrate) bool { return crate.usedToGenerate(args.Rel, existing) }) && !edited(existing) {
			return false
		}
		ownsFiles := slices.ContainsFunc(existing.AttrStrings("srcs"), func(src string) bool { return unclaimed[path.Join(args.Rel, src)] })
		if lacksCrate(existing, gone) {
			return edited(existing) || ownsFiles && !namedAfterCrate(existing, names.crates)
		}
		if ownsFiles {
			return true
		}
		if lacksCrate(existing, missing) {
			return handwritten(existing)
		}
		crate, local := common.LocalSource(args.Rel, existing.AttrString("crate"))
		if existing.Attr("crate") != nil && (!local || crate == "") {
			return true
		}
		seen[existing.Name()] = true
		if target := byName[crate]; target != nil && !seen[target.Name()] {
			if _, owned := rustKinds[target.Kind()]; !owned {
				return true
			}
			if !desired[ruleKey(target)] {
				return stays(target, seen) || edited(existing)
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
		str, strOK := item.(*bzl.StringExpr)
		return strOK && !rule.ShouldKeep(item) && drop(str.Value)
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

func existingDeps(args language.GenerateArgs, defaults crateDefaults, r *rule.Rule) bzl.Expr {
	root := r.AttrString("crate_root")
	existing := closestRule(args, defaults, r, func(existing *rule.Rule) bool { return hasCrateRoot(args.Rel, existing, root) })
	if existing == nil {
		return nil
	}
	return existing.Attr("deps")
}

func closestRule(args language.GenerateArgs, defaults crateDefaults, r *rule.Rule, match func(*rule.Rule) bool) *rule.Rule {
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
		if couldHaveGenerated(args, defaults, existing, []*rule.Rule{r}, existing.AttrKeys()) {
			score++
		}
		if score > best {
			closest, best = existing, score
		}
	}
	return closest
}

func dropListedCrates(used map[string]bool, file *rule.File, deps bzl.Expr, manifest *cargoManifest, owned hubCrates) {
	listed := make(map[string]bool)
	for _, dep := range owned.staying(file, deps) {
		if strings.HasPrefix(dep, "@") {
			// Hub crates are @hub//name; legacy hubs used @hub//:name.
			listed[cratePackage(dep[strings.LastIndexAny(dep, ":/")+1:])] = true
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

func addMacroDeps(used map[string]bool, imports targetImports, manifest *cargoManifest, includeDev bool) {
	for _, name := range imports.macroRefs {
		if dep, ok := manifest.normalDeps[name]; ok && dep.external {
			used[name] = true
		}
		if dep, ok := manifest.devDeps[name]; includeDev && ok && dep.external {
			used[name] = true
		}
	}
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

func couldHaveGenerated(args language.GenerateArgs, defaults crateDefaults, r *rule.Rule, gen []*rule.Rule, attrs []string) bool {
	if r.Attr(compileDataAttr) != nil && !lostItsCrate(args, r) {
		return false
	}
	if slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool {
		name, _ := common.LocalSource(args.Rel, src)
		return name != src
	}) {
		return false
	}
	fresh := crateRule(r.Kind(), "", "", "", nil, args.Rel, false)
	setInitialAttrs(args, fresh, defaults)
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
	return !slices.ContainsFunc(attrs, func(attr string) bool {
		managed := attr == "name" || attr == compileDataAttr || info.MergeableAttrs[attr] || info.ResolveAttrs[attr]
		return !managed && !common.OmittedDefault(r, attr) && !sameValue(fresh.Attr(attr), r.Attr(attr)) && !copied(attr)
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
	named := r.Attr("crate_name") != nil && (keptAttr(r, "crate_name") || r.AttrString("crate_name") != crateNameEscaper.Replace(r.Name()))
	if named && (crate != "" || !copied(func(twin *rule.Rule) bool { return effectiveCrateName(twin) == effectiveCrateName(r) })) {
		return true
	}
	deps := r.Attr("deps")
	if list, ok := deps.(*bzl.ListExpr); deps == nil || ok && len(list.List) == 0 || hasUnitTestName(file, r) {
		return false
	}
	return !copied(func(twin *rule.Rule) bool { return sameValue(twin.Attr("deps"), deps) })
}

func namedAfterCrate(r *rule.Rule, packageCrates []string) bool {
	name, crate := crateNameEscaper.Replace(r.Name()), r.AttrString("crate_name")
	if crate == "" {
		return slices.Contains(rootCrates(r, packageCrates), name)
	}
	return slices.Contains([]string{crate, crate + "_lib", common.BinaryName(crate), common.UnitTestName(crate), common.UnitTestName(common.BinaryName(crate))}, name)
}

func rootCrates(r *rule.Rule, packageCrates []string) []string {
	if r.Kind() == scriptKind {
		name, err := BuildScriptName(r.AttrString("pkg_name"))
		if err != nil {
			return nil
		}
		return []string{name}
	}
	root := effectiveCrateRoot(r)
	stems := []string{strings.TrimSuffix(path.Base(root), ".rs")}
	if dir := path.Base(path.Dir(root)); stems[0] == "lib" || stems[0] == "main" {
		if dir == "src" || dir == "." {
			stems = append(stems, packageCrates...)
		} else {
			stems = append(stems, dir)
		}
	}
	var names []string
	for _, stem := range stems {
		if name, err := common.Normalize(stem); err == nil {
			names = append(names, name, IntegrationTestName(name))
		}
	}
	return names
}

func (l *rustLang) packageCrates(args language.GenerateArgs) ([]string, error) {
	if hasCargoManifest(args) {
		manifest, err := l.cargoManifestAt(args.Config.RepoRoot, args.Rel)
		if err != nil || manifest == nil || manifest.virtual {
			return nil, err
		}
		return []string{manifest.libCrateName(), manifest.packageName}, nil
	}
	dir := path.Base(args.Rel)
	if args.Rel == "" {
		dir = args.Config.RepoName
	}
	return []string{dir}, nil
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
	if crate, local := common.LocalSource(file.Pkg, cmp.Or(r.AttrString("crate"), r.AttrString("coverage_lib"))); local && crate != "" {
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

func checkRegular(c *config.Config, name string, entry fs.DirEntry) error {
	if entry.Type().IsRegular() {
		return nil
	}
	if err := common.CheckRegular(filepath.Join(c.RepoRoot, filepath.FromSlash(name))); errors.Is(err, common.ErrNotRegular) {
		return err
	}
	return nil
}

func relativeTo(base, rel string) string {
	if base == "" {
		return rel
	}
	return strings.TrimPrefix(strings.TrimPrefix(rel, base), "/")
}

func builtRoots(rel string, manifest *cargoManifest, existsSet map[string]bool) []string {
	var roots []string
	for _, target := range manifest.targets {
		root := path.Join(rel, target.path)
		if !target.excluded && len(target.missingFeatures) == 0 && existsSet[root] {
			roots = append(roots, root)
		}
	}
	return roots
}
