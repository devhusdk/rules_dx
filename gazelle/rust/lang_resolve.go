package rust

import (
	"fmt"
	"maps"
	"path"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const resolveExtName = "_resolve"

func findOverride(c *config.Config, name string, find func(*config.Config, resolve.ImportSpec, string) (label.Label, bool)) (label.Label, bool) {
	if c == nil || c.Exts[resolveExtName] == nil {
		return label.NoLabel, false
	}
	return find(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)
}

func peekOverride(c *config.Config, name string) (label.Label, bool) {
	return findOverride(c, name, resolve.FindRuleWithOverride)
}

func useOverride(c *config.Config, name string) (label.Label, bool) {
	return findOverride(c, name, common.FindRuleWithOverride)
}

func resolveImportOverride(c *config.Config, name string) (bool, error) {
	if _, ok := peekOverride(c, name); ok {
		if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
			return false, fmt.Errorf("import %q has both an exact resolve mapping and an ignore directive", name)
		}
		return true, nil
	}
	return false, nil
}

var builtinCrates = map[string]bool{
	"prost":             true,
	"prost_types":       true,
	"runfiles":          true,
	"tokio":             true,
	"tokio_stream":      true,
	"tonic":             true,
	"wasm_bindgen":      true,
	"wasm_bindgen_test": true,
}

func builtinLabel(c *config.Config, from label.Label, name string) string {
	return common.RulesDxLabel(c, "rust", name).Rel(from.Repo, from.Pkg).String()
}

func builtinImport(manifest *cargoManifest, name string) bool {
	if !builtinCrates[name] {
		return false
	}
	_, normal := manifest.normalDeps[name]
	_, dev := manifest.devDeps[name]
	return !normal && !dev
}

func undeclaredImport(c *config.Config, manifest *cargoManifest, name string) bool {
	if builtinImport(manifest, name) {
		return false
	}
	for _, scope := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps} {
		if _, ok := scope[name]; ok {
			return false
		}
	}
	self, err := selfImport(manifest, name)
	return err == nil && !self
}

func selfImport(manifest *cargoManifest, name string) (bool, error) {
	if _, err := CrateName(manifest.packageName); err != nil {
		return false, err
	}
	return name == manifest.libCrateName(), nil
}

func noteDeferred(result *targetImports, name string) {
	if result.deferred == nil {
		result.deferred = make(map[string]bool)
	}
	result.deferred[name] = true
}

type importRules struct {
	sections string
	deps     []map[string]cargoDependency
	implicit bool
}

func (r importRules) allow(manifest *cargoManifest, name string) (bool, error) {
	for _, section := range r.deps {
		if _, ok := section[name]; ok {
			return true, nil
		}
	}
	if !r.implicit {
		return false, nil
	}
	return selfImport(manifest, name)
}

func testImportRules(manifest *cargoManifest) importRules {
	return importRules{sections: "[dev-dependencies]", deps: []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps}, implicit: true}
}

func validateImports(c *config.Config, manifest *cargoManifest, imports targetImports, production, test importRules) error {
	for _, scope := range []struct {
		name    string
		imports []string
		rules   importRules
	}{
		{"production", imports.production, production},
		{"test", imports.test, test},
	} {
		for _, name := range scope.imports {
			mapped, err := resolveImportOverride(c, name)
			if err != nil {
				return err
			}
			if undeclaredImport(c, manifest, name) || (scope.rules.implicit && builtinImport(manifest, name)) {
				continue
			}
			allowed, err := scope.rules.allow(manifest, name)
			switch {
			case allowed:
			case mapped:
				useOverride(c, name)
			case err != nil:
				return err
			default:
				return fmt.Errorf("unresolved %s import %q; declare it in %s or add an exact mapping", scope.name, name, scope.rules.sections)
			}
		}
	}
	return nil
}

func validateCargoImports(c *config.Config, manifest *cargoManifest, kind string, imports targetImports) error {
	production := importRules{sections: "[dependencies]", deps: []map[string]cargoDependency{manifest.normalDeps}, implicit: true}
	if kind == testKind {
		production.deps = append(production.deps, manifest.devDeps)
	}
	return validateImports(c, manifest, imports, production, testImportRules(manifest))
}

func validateExampleImports(c *config.Config, manifest *cargoManifest, imports targetImports) error {
	production := testImportRules(manifest)
	production.sections = "[dependencies] or [dev-dependencies]"
	return validateImports(c, manifest, imports, production, testImportRules(manifest))
}

func validateBuildImports(c *config.Config, manifest *cargoManifest, imports targetImports) error {
	script := importRules{sections: "[build-dependencies]", deps: []map[string]cargoDependency{manifest.buildDeps}}
	return validateImports(c, manifest, imports, script, script)
}

func noteGate(result *targetImports, name string, dep cargoDependency) {
	constraint := dep.platformConstraint()
	gated := constraint != ""
	if prev, seen := result.gated[name]; seen && !prev {
		return
	}
	if gated && result.gated[name] {
		constraint = unionConstraint(constraint, result.gateTarget[name])
	}
	if result.gated == nil {
		result.gated = make(map[string]bool)
	}
	result.gated[name] = gated
	if gated {
		if result.gateTarget == nil {
			result.gateTarget = make(map[string]string)
		}
		result.gateTarget[name] = constraint
	}
}

func noteRename(result *targetImports, name string, dep cargoDependency) {
	if dep.renamed && dep.crate != "" && dep.crate != name {
		if result.renames == nil {
			result.renames = make(map[string]string)
		}
		result.renames[name] = dep.crate
	}
}

func localCargoImports(c *config.Config, manifest *cargoManifest, imports targetImports, includeDev bool) targetImports {
	var result targetImports
	used := importedCrates(imports, includeDev)
	result.libNames = libNameImports(c, manifest, used, includeDev)
	for _, name := range imports.production {
		if builtinImport(manifest, name) {
			result.production = append(result.production, name)
			continue
		}
		if providedByCrateDeps(manifest, name, includeDev) {
			continue
		}
		if dep, ok := manifest.normalDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if includeDev {
			if devDep, depOK := manifest.devDeps[name]; depOK && !devDep.external {
				result.production = append(result.production, name)
				noteRename(&result, name, devDep)
				noteGate(&result, name, devDep)
			} else if _, mapped := peekOverride(c, name); mapped {
				result.production = append(result.production, name)
			} else if undeclaredImport(c, manifest, name) {
				result.production = append(result.production, name)
				noteDeferred(&result, name)
			}
		} else if _, mapped := peekOverride(c, name); mapped {
			result.production = append(result.production, name)
		} else if undeclaredImport(c, manifest, name) {
			result.production = append(result.production, name)
			noteDeferred(&result, name)
		}
	}
	if includeDev {
		for _, name := range imports.test {
			if builtinImport(manifest, name) {
				result.test = append(result.test, name)
				continue
			}
			if providedByCrateDeps(manifest, name, true) {
				continue
			}
			if dep, normal := manifest.normalDeps[name]; normal && !dep.external {
				result.test = append(result.test, name)
				noteRename(&result, name, dep)
				noteGate(&result, name, dep)
			} else if devDep, dev := manifest.devDeps[name]; dev && !devDep.external {
				result.test = append(result.test, name)
				noteRename(&result, name, devDep)
				noteGate(&result, name, devDep)
			} else if _, ok := peekOverride(c, name); ok {
				result.test = append(result.test, name)
			} else if undeclaredImport(c, manifest, name) {
				result.test = append(result.test, name)
				noteDeferred(&result, name)
			}
		}
	}
	appendMirrorPaths(&result, used, manifest.normalDeps)
	if includeDev {
		appendMirrorPaths(&result, used, manifest.devDeps)
		result.addMappedPaths(c, imports, true, manifest.normalDeps, manifest.devDeps)
	} else {
		result.addMappedPaths(c, imports, false, manifest.normalDeps)
	}
	return result
}

func (result *targetImports) addMappedPaths(c *config.Config, imports targetImports, test bool, scopes ...map[string]cargoDependency) {
	mapped := func(refs []string) []string {
		var used []string
		for _, name := range refs {
			inManifest := slices.ContainsFunc(scopes, func(scope map[string]cargoDependency) bool {
				_, found := scope[name]
				return found
			})
			if _, found := peekOverride(c, name); inManifest || !found && !builtinCrates[name] {
				continue
			}
			if imports.declared[name] {
				result.shadowedRefs = append(result.shadowedRefs, name)
			} else {
				used = append(used, name)
			}
		}
		return used
	}
	result.pathRefs = mapped(slices.Concat(imports.pathRefs, imports.shadowedRefs))
	if test {
		result.pathRefsTest = mapped(slices.Concat(imports.pathRefsTest, imports.shadowedTest))
	}
}

func providedByCrateDeps(manifest *cargoManifest, name string, includeDev bool) bool {
	if dep, ok := manifest.normalDeps[name]; ok && dep.external {
		return true
	}
	if dep, ok := manifest.devDeps[name]; ok && dep.external && includeDev {
		return true
	}
	return false
}

func appendMirrorPaths(result *targetImports, used map[string]bool, scopes ...map[string]cargoDependency) {
	seen := make(map[string]bool, len(result.mirrorPaths))
	for _, name := range result.mirrorPaths {
		seen[name] = true
	}
	for _, scope := range scopes {
		for name, dep := range scope {
			if dep.external || dep.depPath == "" || dep.outside && !used[name] {
				continue
			}
			if !dep.renamed && dep.crate != "" {
				name = dep.crate
			}
			if !seen[name] {
				seen[name] = true
				if result.mirrorDirs == nil {
					result.mirrorDirs = make(map[string]string)
				}
				result.mirrorDirs[name] = dep.depPath
				result.mirrorPaths = append(result.mirrorPaths, name)
				noteRename(result, name, dep)
				noteGate(result, name, dep)
			} else {
				noteGate(result, name, dep)
			}
		}
	}
	sort.Strings(result.mirrorPaths)
}

func (imports *targetImports) dropMirrorPathsOf(tested targetImports) {
	imports.mirrorPaths = slices.DeleteFunc(imports.mirrorPaths, func(name string) bool {
		return slices.Contains(tested.mirrorPaths, name) && imports.gated[name] == tested.gated[name] && imports.gateTarget[name] == tested.gateTarget[name]
	})
}

func localCargoExampleImports(c *config.Config, manifest *cargoManifest, imports targetImports) targetImports {
	var result targetImports
	for _, name := range imports.production {
		if builtinImport(manifest, name) {
			result.production = append(result.production, name)
			continue
		}
		if dep, ok := manifest.normalDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if devDep, depOK := manifest.devDeps[name]; depOK && !devDep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, devDep)
			noteGate(&result, name, devDep)
		} else if _, mapped := peekOverride(c, name); mapped {
			result.production = append(result.production, name)
		} else if undeclaredImport(c, manifest, name) {
			result.production = append(result.production, name)
			noteDeferred(&result, name)
		}
	}
	appendMirrorPaths(&result, importedCrates(imports, true), manifest.normalDeps, manifest.devDeps)
	result.addMappedPaths(c, imports, false, manifest.normalDeps, manifest.devDeps)
	return result
}

func localCargoBuildImports(c *config.Config, manifest *cargoManifest, imports targetImports) targetImports {
	var result targetImports
	for _, name := range imports.production {
		if dep, ok := manifest.buildDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if _, mapped := peekOverride(c, name); mapped {
			result.production = append(result.production, name)
		} else if undeclaredImport(c, manifest, name) {
			result.production = append(result.production, name)
			noteDeferred(&result, name)
		}
	}
	for _, name := range imports.test {
		if dep, ok := manifest.buildDeps[name]; ok && !dep.external {
			result.test = append(result.test, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if _, mapped := peekOverride(c, name); mapped {
			result.test = append(result.test, name)
		} else if undeclaredImport(c, manifest, name) {
			result.test = append(result.test, name)
			noteDeferred(&result, name)
		}
	}
	appendMirrorPaths(&result, importedCrates(imports, true), manifest.buildDeps)
	result.addMappedPaths(c, imports, true, manifest.buildDeps)
	return result
}

type hubCrates struct {
	hubs     []string
	packages map[string]bool
}

func manifestHubCrates(hubs []string, manifest *cargoManifest) hubCrates {
	packages := make(map[string]bool)
	for _, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps} {
		for _, dep := range deps {
			if dep.external {
				packages[dep.label] = true
			}
		}
	}
	return hubCrates{hubs: hubs, packages: packages}
}

func (h hubCrates) owns(dep string) bool {
	repo, rest, ok := strings.Cut(strings.TrimPrefix(dep, "@"), "//")
	if !ok || !strings.HasPrefix(dep, "@") || !slices.Contains(h.hubs, repo) {
		return false
	}
	rest = strings.TrimPrefix(rest, ":")
	return h.packages[rest] || h.packages[cratePackage(rest)]
}

func (h hubCrates) without(labels []string) []string {
	var out []string
	for _, dep := range labels {
		if !h.owns(dep) {
			out = append(out, dep)
		}
	}
	return out
}

func (h hubCrates) stays(item *bzl.StringExpr) bool {
	return rule.ShouldKeep(item) || !h.owns(item.Value)
}

// staying returns the listed labels in deps that Gazelle leaves alone.
func (h hubCrates) staying(file *rule.File, deps bzl.Expr) []string {
	var out []string
	hand := splitDeps(file, deps)
	fixed := make(map[label.Label]bool)
	for _, dep := range hand.fixedLabels(file) {
		fixed[common.CanonicalLabel(label.NoLabel, dep)] = true
	}
	for _, item := range common.ListStrings(deps) {
		yields := fixed[common.CanonicalLabel(label.NoLabel, item.Value)] && slices.Contains(hand.items, item) && !rule.ShouldKeep(item)
		if h.stays(item) && !yields {
			out = append(out, item.Value)
		}
	}
	return out
}

func isLockVersion(s string) bool {
	core, _, _ := strings.Cut(s, "+")
	core, _, _ = strings.Cut(core, "-")
	parts := strings.Split(core, ".")
	return len(parts) == 3 && parseSemver(core)[0] >= 0
}

type cargoDeps struct {
	from       label.Label
	file       *rule.File
	computed   bool
	owned      hubCrates
	replaced   []string
	dropCall   bool
	cratesOnly bool
	pathDeps   map[string][]string
	removed    func(dep string) bool
}

var crateDepsScopes = []string{"normal", "normal_dev", "build"}

func pathDepsByScope(manifest *cargoManifest) map[string][]string {
	paths := make(map[string][]string)
	for i, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps} {
		for _, dep := range deps {
			if !dep.external && dep.depPath != "" {
				paths[crateDepsScopes[i]] = append(paths[crateDepsScopes[i]], dep.depPath)
			}
		}
	}
	return paths
}

func (d cargoDeps) pathDepsIn(calls []bzl.Expr) map[label.Label]bool {
	labels := make(map[label.Label]bool)
	for _, part := range calls {
		call, ok := part.(*bzl.CallExpr)
		if !ok || callTurnsOn(call, cratesOnlyArg) {
			continue
		}
		scopes := slices.DeleteFunc(slices.Clone(crateDepsScopes), func(scope string) bool { return !callTurnsOn(call, scope) })
		if len(scopes) == 0 {
			scopes = []string{"normal"}
		}
		for _, scope := range scopes {
			for _, dir := range d.pathDeps[scope] {
				if provider, found := providerLabel(providerRelOf(d.from.Pkg, dir)); found {
					labels[provider] = true
				}
			}
		}
	}
	return labels
}

func setCargoAttrs(r *rule.Rule, manifest *cargoManifest, includeDev bool, used, libNames map[string]bool, owned hubCrates, exact bool) cargoDeps {
	external := hasExternal(manifest.normalDeps) || (includeDev && hasExternal(manifest.devDeps))
	picked, _, _ := externalDepsUsed(manifest, includeDev, used, libNames)
	call := cargoCall("all_crate_deps", includeDev)
	call.cratesOnly = hasPathDep(manifest.normalDeps) || (includeDev && hasPathDep(manifest.devDeps))
	deps := crateDepsCall{call: call, external: external, unused: len(picked) == 0, exact: exact, owned: owned}
	r.SetAttr("deps", deps)
	setAliasesForRenamedOrPathDeps(r, manifest, cargoCall("aliases", includeDev))
	return cargoDeps{owned: owned, dropCall: deps.dropsHandCall(), cratesOnly: call.cratesOnly, pathDeps: pathDepsByScope(manifest)}
}

func externalDepsUsed(manifest *cargoManifest, includeDev bool, used, libNames map[string]bool) (picked map[string]cargoDependency, all, targeted bool) {
	scope := make(map[string]cargoDependency)
	scopes := []map[string]cargoDependency{manifest.normalDeps}
	if includeDev {
		scopes = append(scopes, manifest.devDeps)
	}
	for _, deps := range scopes {
		for name, dep := range deps {
			if _, seen := scope[name]; !seen && dep.external {
				scope[name] = dep
			}
		}
	}
	picked = make(map[string]cargoDependency)
	for name, dep := range scope {
		if used[name] || libNames[strings.ReplaceAll(dep.label, "-", "_")] || libNames[strings.ReplaceAll(dep.label, "-", "")] {
			picked[name] = dep
			targeted = targeted || dep.targeted
		}
	}
	return picked, len(picked) == len(scope), targeted
}

func exactCrateLabels(manifest *cargoManifest, includeDev bool, used, libNames map[string]bool, hub string, locked lockedCrates, follow bool) map[string]string {
	picked, all, targeted := externalDepsUsed(manifest, includeDev, used, libNames)
	if len(picked) == 0 || targeted || (all && !follow && !manifest.outsidePathDep) {
		return nil
	}
	labels := make(map[string]string, len(picked))
	for name, dep := range picked {
		label, ok := locked.label(hub, dep)
		if !ok {
			return nil
		}
		alias := ""
		if dep.renamed {
			alias = name
		}
		labels[label] = alias
	}
	return labels
}

func setScriptAttrs(r *rule.Rule, manifest *cargoManifest, owned hubCrates, unused, exact bool) {
	if hasExternal(manifest.buildDeps) {
		call := cargoBuildCall()
		call.name = "all_crate_deps"
		call.cratesOnly = hasPathDep(manifest.buildDeps)
		r.SetAttr("deps", crateDepsCall{call: call, external: true, unused: unused, exact: exact, owned: owned})
	}
	setAliasesForRenamedOrPathDeps(r, manifest, cargoBuildCall())
}

func setAliasesForRenamedOrPathDeps(r *rule.Rule, manifest *cargoManifest, call cargoCallExpr) {
	scopes := []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps}
	if !slices.ContainsFunc(scopes, hasExternal) {
		return
	}
	for _, deps := range scopes {
		for _, dep := range deps {
			if dep.renamed || !dep.external {
				r.SetAttr("aliases", call)
				return
			}
		}
	}
}

func libNameImports(c *config.Config, manifest *cargoManifest, used map[string]bool, includeDev bool) map[string]bool {
	candidates := unimportedLibNames(manifest.normalDeps, used)
	if includeDev {
		for name := range unimportedLibNames(manifest.devDeps, used) {
			candidates[name] = true
		}
	}
	names := make(map[string]bool)
	for name := range used {
		if !candidates[name] {
			continue
		}
		if _, mapped := peekOverride(c, name); mapped || common.MatchingIgnore(c, languageName, name) != nil {
			continue
		}
		if undeclaredImport(c, manifest, name) {
			names[name] = true
		}
	}
	if len(names) == 0 {
		return nil
	}
	return names
}

func unimportedLibNames(deps map[string]cargoDependency, used map[string]bool) map[string]bool {
	names := make(map[string]bool)
	for name, dep := range deps {
		if dep.external && !used[name] {
			names[strings.ReplaceAll(dep.label, "-", "_")] = true
			names[strings.ReplaceAll(dep.label, "-", "")] = true
		}
	}
	return names
}

func hasExternal(deps map[string]cargoDependency) bool {
	for _, dep := range deps {
		if dep.external {
			return true
		}
	}
	return false
}

func hasPathDep(deps map[string]cargoDependency) bool {
	for _, dep := range deps {
		if !dep.external {
			return true
		}
	}
	return false
}

const resolvedKey = "dx_resolved"

func (l *rustLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	l.resolvePrograms(r)
	if written, ok := raw.(writtenImports); ok {
		l.resolveWritten(c, ix, rc, r, written, from)
		return
	}
	imports, ok := raw.(targetImports)
	if !ok || r.PrivateAttr(resolvedKey) != nil {
		return
	}
	r.SetPrivateAttr(resolvedKey, true)
	before := slices.Clone(imports.listed)
	if imports.resolveFollow != nil {
		imports.resolveFollow(&imports)
	}
	removed := func(dep string) bool { return common.IsRemovedTarget(c, from, dep) }
	imports.listed = slices.DeleteFunc(slices.Clone(imports.listed), removed)
	imports.writtenDeps = slices.DeleteFunc(slices.Clone(imports.writtenDeps), removed)
	all := append([]string{}, imports.production...)
	if r.Kind() == testKind {
		all = append(all, imports.test...)
	}
	deps := make(map[string]bool)
	androidDeps := make(map[string]bool)
	platformDeps := make(map[string]map[string]bool)
	addDep := func(name, dep string) {
		if imports.gated[name] {
			constraint := imports.gateTarget[name]
			if constraint == "" || constraint == androidPlatformConstraint {
				androidDeps[dep] = true
				return
			}
			if platformDeps[constraint] == nil {
				platformDeps[constraint] = make(map[string]bool)
			}
			platformDeps[constraint][dep] = true
			return
		}
		deps[dep] = true
	}
	aliases := make(map[string]string)
	lookup := func(name string) []resolve.FindResult {
		target := name
		if crate, crateOK := imports.renames[name]; crateOK {
			target = crate
		}
		return ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: target}, languageName)
	}
	noteAlias := func(name string, match resolve.FindResult) {
		if _, renamed := imports.renames[name]; !renamed {
			return
		}
		rel := match.Label.Rel(from.Repo, from.Pkg).String()
		if prev, dup := aliases[rel]; dup && prev != name {
			l.fail(common.InPackage(from.Pkg), "rust: %s: %s is imported under conflicting aliases %q and %q", from, rel, prev, name)
			return
		}
		aliases[rel] = name
	}
	lists := func(choice string) bool {
		target := common.CanonicalLabel(from, choice)
		return slices.ContainsFunc(imports.listed, func(dep string) bool { return common.CanonicalLabel(from, dep) == target })
	}
	find := func(name string) []resolve.FindResult {
		matches := lookup(name)
		if len(matches) > 1 {
			if i := slices.IndexFunc(matches, func(m resolve.FindResult) bool { return m.Label == from }); i >= 0 {
				return matches[i : i+1]
			}
			var chosen []resolve.FindResult
			for _, match := range matches {
				if lists(match.Label.String()) {
					chosen = append(chosen, match)
				}
			}
			if len(chosen) > 0 {
				return chosen
			}
		}
		return matches
	}
	addOnly := func(name string, labels []string) bool {
		if len(labels) > 1 {
			slices.Sort(labels)
			l.errors = append(l.errors, common.AmbiguousImportError(c, "rust", from, name, "["+strings.Join(labels, ", ")+"]"))
			return true
		}
		if len(labels) == 1 {
			addDep(name, labels[0])
		}
		return len(labels) == 1
	}
	if imports.noManifest {
		imports.listed = slices.Concat(imports.listed, imports.mappedCrates(c, r.Kind() == testKind))
	}
	taken := imports.takenByAnotherName(c, r.Kind() == testKind)
	mappedAway := mappedToAnotherName(c)
	var skipped []label.Label
	mapped := func(target label.Label) bool {
		if !mappedAway(target) {
			return false
		}
		skipped = append(skipped, target)
		return true
	}
	addListed := func(name string, skip func(label.Label) bool) bool {
		labels := listedCrates(from, imports, name, skip)
		if len(labels) == 0 {
			// A test gets the deps of the crate it tests, and Gazelle never drops the fixed ones.
			return imports.noManifest && len(externalsNaming(from, imports.testedFixed, name, skip)) > 0
		}
		if !slices.ContainsFunc(labels, func(dep string) bool { return !slices.Contains(imports.fixedDeps, dep) }) {
			// The branches of a select may each name their own crate.
			for _, dep := range labels {
				addDep(name, dep)
			}
			return true
		}
		for _, match := range lookup(name) {
			if match.Label != from && lists(match.Label.String()) {
				labels = append(labels, match.Label.Rel(from.Repo, from.Pkg).String())
			}
		}
		return addOnly(name, labels)
	}
	addDropped := func(name string, skip func(label.Label) bool) bool {
		return imports.noManifest && addOnly(name, externalsNaming(from, imports.droppedDeps, name, skip))
	}
	useLinesOfSkippedCrates := func() {
		for _, target := range skipped {
			if len(externalsNaming(from, slices.Collect(maps.Keys(deps)), crateOf(target), func(dep label.Label) bool { return dep != target })) == 0 {
				useLinesTo(c, target)
			}
		}
		skipped = nil
	}
	addProvided := func(name string) bool {
		defer useLinesOfSkippedCrates()
		if addListed(name, mapped) {
			return true
		}
		listsLocal := slices.ContainsFunc(lookup(name), func(match resolve.FindResult) bool { return lists(match.Label.String()) })
		return !listsLocal && (addListed(name, taken) || addDropped(name, mapped) || addDropped(name, taken))
	}
	addLocked := func(name string) bool {
		if !imports.noManifest {
			return false
		}
		labels, err := l.workspaceCrate(c, from.Pkg, name)
		if err != nil {
			l.fail(common.InPackage(from.Pkg), "rust: %s: import %q: %v", from, name, err)
			return true
		}
		return addOnly(name, labels)
	}
	naming := func(labels []string, name string) []string {
		return slices.DeleteFunc(slices.Clone(labels), func(dep string) bool { return !labelNamesCrate(from, dep, name) })
	}
	keepWritten := func(name string) bool {
		written := naming(imports.writtenDeps, name)
		for _, dep := range written {
			addDep(name, dep)
		}
		return len(written) > 0
	}
	addUnindexed := func(name string) bool {
		target, found := unindexedProvider(c, from.Pkg, imports.mirrorDirs[name])
		if found {
			addDep(name, target.Rel(from.Repo, from.Pkg).String())
			noteAlias(name, resolve.FindResult{Label: target})
		}
		return found
	}
	droppedPath := false
	libless := func(name string) bool {
		if !slices.Contains(imports.mirrorPaths, name) || !l.lacksLibrary(c, providerRelOf(from.Pkg, imports.mirrorDirs[name])) || len(find(name)) > 0 {
			return false
		}
		manifest := path.Join(from.Pkg, cargoManifestFile)
		common.NoticeSkippedFileOnce(manifest+" "+name, manifest, fmt.Sprintf("has a path dependency on %q, which has no library, so no dep was generated for it", imports.mirrorDirs[name]))
		droppedPath = true
		return true
	}
	for _, name := range all {
		if libless(name) {
			continue
		}
		if override, found := useOverride(c, name); found {
			if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
				ignore.MarkUsed(from.Pkg)
				l.fail(common.InPackage(from.Pkg), "rust: %s: import %q has both an exact resolve mapping and ignore", from, name)
				continue
			}
			addDep(name, override.Rel(from.Repo, from.Pkg).String())
			continue
		}
		if dep, named := imports.writtenNames[name]; named && lists(dep) {
			addDep(name, dep)
			aliases[dep] = name
			continue
		}
		if imports.deferred[name] {
			if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
				ignore.MarkUsed(from.Pkg)
				continue
			}
		}
		if common.MatchingIgnore(c, languageName, name) == nil && addProvided(name) {
			continue
		}
		matches := find(name)
		switch len(matches) {
		case 1:
			if matches[0].Label != from {
				addDep(name, matches[0].Label.Rel(from.Repo, from.Pkg).String())
				noteAlias(name, matches[0])
			}
		case 0:
			if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
				ignore.MarkUsed(from.Pkg)
				continue
			}
			if builtinCrates[name] {
				deps[builtinLabel(c, from, name)] = true
				continue
			}
			if imports.libNames[name] || addLocked(name) || addListed(name, neverTaken) {
				continue
			}
			if slices.Contains(imports.mirrorPaths, name) && (keepWritten(name) || addUnindexed(name)) {
				continue
			}
			if imports.deferred[name] {
				l.errors = append(l.errors, common.UnresolvedImportError(c, "rust", from, name, fmt.Sprintf("undeclared import: declare it in the crate manifest, add a local rust_library with crate_name %q, or an exact # gazelle:resolve", name)))
				continue
			}
			if crate, renamed := imports.renames[name]; renamed {
				l.errors = append(l.errors, common.UnresolvedImportError(c, "rust", from, name, fmt.Sprintf("renamed package crate %q; add a local crate, Cargo mapping, or exact # gazelle:resolve", crate)))
				continue
			}
			hint := unresolvedHint
			if lines := linesForMappedCrate(c, name); len(lines) > 0 {
				hint = "add a local crate, or " + strings.Join(lines, " or ")
			}
			if stale := externalsNaming(from, imports.staleDeps, name, neverTaken); len(stale) > 0 {
				hint = fmt.Sprintf("the Cargo.lock of the hub no longer offers %s from deps; add the crate to Cargo.toml, or map the import with an exact # gazelle:resolve", strings.Join(stale, ", "))
			}
			l.errors = append(l.errors, common.UnresolvedImportError(c, "rust", from, name, hint))
		default:
			l.errors = append(l.errors, common.AmbiguousImportError(c, "rust", from, name, formatMatches(matches)))
		}
	}
	softRefs := append(append([]string{}, imports.mirrorPaths...), imports.pathRefs...)
	if r.Kind() == testKind {
		softRefs = append(softRefs, imports.pathRefsTest...)
	}
	var unknown []string
	for _, name := range softRefs {
		if libless(name) {
			continue
		}
		if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
			ignore.MarkUsed(from.Pkg)
			continue
		}
		if override, found := useOverride(c, name); found {
			addDep(name, override.Rel(from.Repo, from.Pkg).String())
			continue
		}
		if addProvided(name) {
			continue
		}
		matches := find(name)
		if len(matches) == 1 {
			if matches[0].Label != from {
				addDep(name, matches[0].Label.Rel(from.Repo, from.Pkg).String())
				noteAlias(name, matches[0])
			}
			continue
		}
		if len(matches) > 1 && !imports.declared[name] {
			l.errors = append(l.errors, common.AmbiguousImportError(c, "rust", from, name, formatMatches(matches)))
			continue
		}
		if builtinCrates[name] && len(matches) == 0 && !imports.declared[name] {
			deps[builtinLabel(c, from, name)] = true
			continue
		}
		if !imports.declared[name] && addLocked(name) {
			continue
		}
		if addListed(name, neverTaken) || keepWritten(name) {
			continue
		}
		if slices.Contains(imports.mirrorPaths, name) {
			if slices.Contains(all, name) {
				continue
			}
			if addUnindexed(name) {
				continue
			}
			dir := imports.mirrorDirs[name]
			l.errors = append(l.errors, common.UnresolvedImportError(c, "rust", from, name, fmt.Sprintf("%s has a path dependency on %q, but no target provides its crate; add a rust_library there, or an exact # gazelle:resolve", path.Join(from.Pkg, cargoManifestFile), dir)))
			continue
		}
		if !imports.declared[name] {
			unknown = append(unknown, name)
		}
	}
	for _, name := range imports.libraryRefs {
		if len(naming(slices.Concat(imports.testedDeps, imports.testedFixed), name)) == 0 {
			keepWritten(name)
		}
	}
	for _, dep := range imports.writtenDeps {
		// Why: no Rust import names a C library or a build script, so the source cannot show that the crate stopped using it.
		if slices.ContainsFunc(common.TargetKinds(c, from, dep), func(kind string) bool { return !strings.HasPrefix(kind, "rust_") }) {
			deps[dep] = true
		}
	}
	for _, dep := range imports.inheritedDeps {
		if target := common.CanonicalLabel(from, dep); target.Repo == "" && target.Pkg == from.Pkg && !target.Relative {
			addLocalDep(deps, from, target.Name)
			continue
		}
		deps[dep] = true
	}
	for dep, alias := range imports.crateLabels {
		deps[dep] = true
		if alias != "" {
			aliases[dep] = alias
		}
	}
	if imports.siblingLib != "" && imports.siblingLib != from.Name {
		addLocalDep(deps, from, imports.siblingLib)
	}
	if imports.scriptDep != "" && imports.scriptDep != from.Name {
		addLocalDep(deps, from, imports.scriptDep)
	}
	if len(aliases) > 0 {
		r.SetAttr("aliases", aliasesUnionExpr{base: r.Attr("aliases"), extra: aliases})
	}
	itself := func(dep string, _ bool) bool {
		return common.CanonicalLabel(from, dep) == common.CanonicalLabel(from, from.String())
	}
	macros := make(map[label.Label]bool)
	for _, macro := range imports.macroDeps {
		macros[common.CanonicalLabel(from, macro)] = true
	}
	if l.linksDevVariants(r) {
		l.useDevVariants(from, deps, androidDeps)
		l.useDevVariants(from, slices.Collect(maps.Values(platformDeps))...)
		imports.macroDeps = slices.Clone(imports.macroDeps)
		for i, macro := range imports.macroDeps {
			variant := l.devVariantLabel(from, macro)
			imports.macroDeps[i] = variant
			macros[common.CanonicalLabel(from, variant)] = true
		}
	}
	placed := func(dep string, set bool) bool { return itself(dep, set) || macros[common.CanonicalLabel(from, dep)] }
	maps.DeleteFunc(deps, placed)
	maps.DeleteFunc(androidDeps, placed)
	for _, set := range platformDeps {
		maps.DeleteFunc(set, placed)
	}
	labels := common.UnionLabels(from, slices.Sorted(maps.Keys(deps)))
	listed := make(map[label.Label]bool, len(labels))
	for _, dep := range labels {
		listed[common.CanonicalLabel(from, dep)] = true
	}
	if len(unknown) > 0 {
		l.failLostDeps(c, from, slices.Concat(imports.writtenDeps, imports.staleDeps), listed, unknown)
	}
	inList := func(dep string, _ bool) bool { return listed[common.CanonicalLabel(from, dep)] }
	maps.DeleteFunc(androidDeps, inList)
	platform := make(map[string][]string)
	for constraint, set := range platformDeps {
		maps.DeleteFunc(set, inList)
		if len(set) > 0 {
			platform[selectKeys(c, constraint)] = slices.Sorted(maps.Keys(set))
		}
	}
	android := slices.Sorted(maps.Keys(androidDeps))
	if r.Attr("deps") != nil || len(android) > 0 || len(platform) > 0 || imports.cargoDeps.computed {
		common.RecordDeps(c, from, canonicalLabels(from, before))
	}
	if len(labels) == 0 && len(android) == 0 && len(platform) == 0 && !imports.cargoDeps.computed && len(imports.cargoDeps.replaced) == 0 && !droppedPath {
		return
	}
	var needed []label.Label
	for _, set := range append(slices.Collect(maps.Values(platform)), labels, android) {
		needed = append(needed, canonicalLabels(from, set)...)
	}
	common.RecordDeps(c, from, needed)
	policy := imports.cargoDeps
	policy.from = from
	policy.removed = removed
	if len(android) > 0 || len(platform) > 0 || policy.computed {
		switch existing := r.Attr("deps"); existing.(type) {
		case nil:
			r.SetAttr("deps", depsConcatExpr{extra: labels, android: android, platform: platform, policy: policy})
		case *bzl.ListExpr:
			r.SetAttr("deps", depsConcatExpr{extra: common.UnionLabels(from, r.AttrStrings("deps"), labels), android: android, platform: platform, policy: policy})
		default:
			r.SetAttr("deps", depsConcatExpr{base: existing, extra: labels, android: android, platform: platform, policy: policy})
		}
		return
	}
	switch existing := r.Attr("deps"); existing.(type) {
	case nil:
		r.SetAttr("deps", common.KeepSelects(from, labels))
	case *bzl.ListExpr:
		r.SetAttr("deps", depsConcatExpr{extra: common.UnionLabels(from, r.AttrStrings("deps"), labels), policy: policy})
	default:
		r.SetAttr("deps", depsConcatExpr{base: existing, extra: labels, policy: policy})
	}
}

func (l *rustLang) lacksLibrary(c *config.Config, rel string) bool {
	if escapesRepo(rel) {
		return false
	}
	manifest, err := l.cargoManifestAt(c.RepoRoot, rel)
	if err != nil || manifest == nil {
		return false
	}
	root := cargoMainRoots[libraryKind]
	for _, target := range manifest.targets {
		if target.kind == libraryKind && target.path != "" {
			root = target.path
		}
	}
	return !common.IsFile(c, path.Join(rel, root))
}

func unindexedProvider(c *config.Config, pkg, dir string) (label.Label, bool) {
	rel := providerRelOf(pkg, dir)
	if dir == "" || !common.HasBuildFile(c, rel) {
		return label.NoLabel, false
	}
	target, found := providerLabel(rel)
	return target, found && !common.IsWithheldTarget(c, target)
}

func providerLabel(rel string) (label.Label, bool) {
	name, err := common.Normalize(path.Base(rel))
	if rel == "" || escapesRepo(rel) || err != nil {
		return label.NoLabel, false
	}
	return label.New("", rel, name), true
}

func canonicalLabels(from label.Label, deps []string) []label.Label {
	labels := make([]label.Label, len(deps))
	for i, dep := range deps {
		labels[i] = common.CanonicalLabel(from, dep)
	}
	return labels
}

func mappedImports(c *config.Config) map[label.Label][]string {
	if cfg, ok := c.Exts[languageName].(*rustConfig); ok {
		return cfg.mapped
	}
	return nil
}

func (l *rustLang) failLostDeps(c *config.Config, from label.Label, written []string, listed map[label.Label]bool, unknown []string) {
	for _, dep := range written {
		if target := common.CanonicalLabel(from, dep); target.Repo != "" && !listed[target] {
			if crate := crateTarget(from, dep); len(namesInUse(c, crate)) > 0 {
				useLinesTo(c, crate)
				continue
			}
			l.fail(common.InPackage(from.Pkg), "rust: %s: no import needs dep %q, but no known crate provides the path root %s; add \"# gazelle:resolve rust <crate> %s\" for the crate it provides, or remove the dep", from, dep, strings.Join(unknown, ", "), dep)
		}
	}
}

func addLocalDep(deps map[string]bool, from label.Label, name string) {
	local := label.New("", from.Pkg, name)
	maps.DeleteFunc(deps, func(dep string, _ bool) bool { return common.CanonicalLabel(from, dep) == local })
	deps[":"+name] = true
}

func formatMatches(matches []resolve.FindResult) string { return common.FormatMatches(matches) }
