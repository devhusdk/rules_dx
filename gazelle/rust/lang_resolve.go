package rust

import (
	"fmt"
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

func lookupOverride(c *config.Config, name string) (label.Label, bool) {
	var zero label.Label
	if c == nil {
		return zero, false
	}
	if _, ok := c.Exts[resolveExtName]; !ok {
		return zero, false
	}
	return resolve.FindRuleWithOverride(c, resolve.ImportSpec{Lang: languageName, Imp: name}, languageName)
}

func resolveImportOverride(c *config.Config, name string) (bool, error) {
	if _, ok := lookupOverride(c, name); ok {
		if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
			return false, fmt.Errorf("import %q has both an exact resolve mapping and an ignore directive", name)
		}
		return true, nil
	}
	return false, nil
}

const (
	builtinRunfilesImport = "runfiles"
	builtinRunfilesLabel  = "@rules_rust//rust/runfiles"
	rulesDxModule         = "rules_dx"
	rustProstRepo         = "rules_rust_prost"
)

var builtinProstCrates = map[string]bool{"prost": true, "prost_types": true, "tonic": true}

func builtinCrate(c *config.Config, name string) bool {
	if name == builtinRunfilesImport {
		return true
	}
	return builtinProstCrates[name] && c != nil && c.RepoRoot != "" && common.ModuleRepos(c.RepoRoot)[rustProstRepo]
}

func builtinLabel(c *config.Config, from label.Label, name string) string {
	if name == builtinRunfilesImport {
		return builtinRunfilesLabel
	}
	repo := ""
	if c.ModuleToApparentName != nil {
		repo = c.ModuleToApparentName(rulesDxModule)
	}
	if repo == "" {
		repo = rulesDxModule
	}
	return label.New(repo, "rust", name).Rel(from.Repo, from.Pkg).String()
}

func builtinImport(c *config.Config, manifest *cargoManifest, name string) bool {
	if !builtinCrate(c, name) {
		return false
	}
	_, normal := manifest.normalDeps[name]
	_, dev := manifest.devDeps[name]
	return !normal && !dev
}

func undeclaredImport(c *config.Config, manifest *cargoManifest, name string) bool {
	if builtinImport(c, manifest, name) {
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

func validateCargoImports(c *config.Config, manifest *cargoManifest, kind string, imports targetImports) error {
	for _, name := range imports.production {
		mapped, err := resolveImportOverride(c, name)
		if err != nil {
			return err
		}
		if mapped || builtinImport(c, manifest, name) || undeclaredImport(c, manifest, name) {
			continue
		}
		_, normal := manifest.normalDeps[name]
		_, dev := manifest.devDeps[name]
		if !normal && !(kind == testKind && dev) {
			self, err := selfImport(manifest, name)
			if err != nil {
				return err
			}
			if self {
				continue
			}
			return fmt.Errorf("unresolved production import %q; declare it in [dependencies] or add an exact mapping", name)
		}
	}
	for _, name := range imports.test {
		mapped, err := resolveImportOverride(c, name)
		if err != nil {
			return err
		}
		if mapped || builtinImport(c, manifest, name) || undeclaredImport(c, manifest, name) {
			continue
		}
		_, normal := manifest.normalDeps[name]
		_, dev := manifest.devDeps[name]
		if !normal && !dev {
			self, err := selfImport(manifest, name)
			if err != nil {
				return err
			}
			if self {
				continue
			}
			return fmt.Errorf("unresolved test import %q; declare it in [dev-dependencies] or add an exact mapping", name)
		}
	}
	return nil
}

func validateExampleImports(c *config.Config, manifest *cargoManifest, imports targetImports) error {
	for _, name := range imports.production {
		mapped, err := resolveImportOverride(c, name)
		if err != nil {
			return err
		}
		if mapped || builtinImport(c, manifest, name) || undeclaredImport(c, manifest, name) {
			continue
		}
		_, normal := manifest.normalDeps[name]
		_, dev := manifest.devDeps[name]
		if !normal && !dev {
			self, err := selfImport(manifest, name)
			if err != nil {
				return err
			}
			if self {
				continue
			}
			return fmt.Errorf("unresolved production import %q; declare it in [dependencies] or [dev-dependencies] or add an exact mapping", name)
		}
	}
	for _, name := range imports.test {
		mapped, err := resolveImportOverride(c, name)
		if err != nil {
			return err
		}
		if mapped || builtinImport(c, manifest, name) || undeclaredImport(c, manifest, name) {
			continue
		}
		_, normal := manifest.normalDeps[name]
		_, dev := manifest.devDeps[name]
		if !normal && !dev {
			self, err := selfImport(manifest, name)
			if err != nil {
				return err
			}
			if self {
				continue
			}
			return fmt.Errorf("unresolved test import %q; declare it in [dev-dependencies] or add an exact mapping", name)
		}
	}
	return nil
}

func validateBuildImports(c *config.Config, manifest *cargoManifest, imports targetImports) error {
	check := func(names []string, scope string) error {
		for _, name := range names {
			mapped, err := resolveImportOverride(c, name)
			if err != nil {
				return err
			}
			if mapped || undeclaredImport(c, manifest, name) {
				continue
			}
			if _, ok := manifest.buildDeps[name]; !ok {
				return fmt.Errorf("unresolved %s import %q; declare it in [build-dependencies] or add an exact mapping", scope, name)
			}
		}
		return nil
	}
	if err := check(imports.production, "production"); err != nil {
		return err
	}
	return check(imports.test, "test")
}

func noteGate(result *targetImports, name string, dep cargoDependency) {
	constraint := dep.platformConstraint()
	gated := constraint != ""
	if prev, seen := result.gated[name]; seen && !prev {
		return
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
	if dep.crate != "" && dep.crate != name {
		if result.renames == nil {
			result.renames = make(map[string]string)
		}
		result.renames[name] = dep.crate
	}
}

func localCargoImports(c *config.Config, manifest *cargoManifest, imports targetImports, includeDev bool) targetImports {
	var result targetImports
	result.libNames = libNameImports(c, manifest, importedCrates(imports, includeDev), includeDev)
	for _, name := range imports.production {
		if builtinImport(c, manifest, name) {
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
			if dep, ok := manifest.devDeps[name]; ok && !dep.external {
				result.production = append(result.production, name)
				noteRename(&result, name, dep)
				noteGate(&result, name, dep)
			} else if _, ok := lookupOverride(c, name); ok {
				result.production = append(result.production, name)
			} else if undeclaredImport(c, manifest, name) {
				result.production = append(result.production, name)
				noteDeferred(&result, name)
			}
		} else if _, ok := lookupOverride(c, name); ok {
			result.production = append(result.production, name)
		} else if undeclaredImport(c, manifest, name) {
			result.production = append(result.production, name)
			noteDeferred(&result, name)
		}
	}
	if includeDev {
		for _, name := range imports.test {
			if builtinImport(c, manifest, name) {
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
			} else if dep, dev := manifest.devDeps[name]; dev && !dep.external {
				result.test = append(result.test, name)
				noteRename(&result, name, dep)
				noteGate(&result, name, dep)
			} else if _, ok := lookupOverride(c, name); ok {
				result.test = append(result.test, name)
			} else if undeclaredImport(c, manifest, name) {
				result.test = append(result.test, name)
				noteDeferred(&result, name)
			}
		}
	}
	appendMirrorPaths(&result, manifest.normalDeps)
	if includeDev {
		appendMirrorPaths(&result, manifest.devDeps)
	}
	return result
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

func appendMirrorPaths(result *targetImports, scopes ...map[string]cargoDependency) {
	seen := make(map[string]bool, len(result.mirrorPaths))
	for _, name := range result.mirrorPaths {
		seen[name] = true
	}
	for _, scope := range scopes {
		for name, dep := range scope {
			if !dep.external && dep.depPath != "" && !seen[name] {
				seen[name] = true
				result.mirrorPaths = append(result.mirrorPaths, name)
				noteRename(result, name, dep)
				noteGate(result, name, dep)
			}
		}
	}
	sort.Strings(result.mirrorPaths)
}

func localCargoExampleImports(c *config.Config, manifest *cargoManifest, imports targetImports) targetImports {
	var result targetImports
	for _, name := range imports.production {
		if builtinImport(c, manifest, name) {
			result.production = append(result.production, name)
			continue
		}
		if dep, ok := manifest.normalDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if dep, ok := manifest.devDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if _, ok := lookupOverride(c, name); ok {
			result.production = append(result.production, name)
		} else if undeclaredImport(c, manifest, name) {
			result.production = append(result.production, name)
			noteDeferred(&result, name)
		}
	}
	appendMirrorPaths(&result, manifest.normalDeps, manifest.devDeps)
	return result
}

func localCargoBuildImports(c *config.Config, manifest *cargoManifest, imports targetImports) targetImports {
	var result targetImports
	for _, name := range imports.production {
		if dep, ok := manifest.buildDeps[name]; ok && !dep.external {
			result.production = append(result.production, name)
			noteRename(&result, name, dep)
			noteGate(&result, name, dep)
		} else if _, ok := lookupOverride(c, name); ok {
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
		} else if _, ok := lookupOverride(c, name); ok {
			result.test = append(result.test, name)
		} else if undeclaredImport(c, manifest, name) {
			result.test = append(result.test, name)
			noteDeferred(&result, name)
		}
	}
	appendMirrorPaths(&result, manifest.buildDeps)
	return result
}

type hubCrates struct {
	hub      string
	packages map[string]bool
}

func manifestHubCrates(hub string, manifest *cargoManifest) hubCrates {
	packages := make(map[string]bool)
	for _, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps} {
		for _, dep := range deps {
			if dep.external {
				packages[dep.label] = true
			}
		}
	}
	return hubCrates{hub: hub, packages: packages}
}

func (h hubCrates) owns(dep string) bool {
	rest, ok := strings.CutPrefix(dep, "@"+h.hub+"//")
	if !ok {
		return false
	}
	rest = strings.TrimPrefix(rest, ":")
	if h.packages[rest] {
		return true
	}
	for i := range len(rest) {
		if rest[i] == '-' && h.packages[rest[:i]] && isLockVersion(rest[i+1:]) {
			return true
		}
	}
	return false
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

func isLockVersion(s string) bool {
	core, _, _ := strings.Cut(s, "+")
	core, _, _ = strings.Cut(core, "-")
	parts := strings.Split(core, ".")
	return len(parts) == 3 && parseSemver(core)[0] >= 0
}

type cargoDeps struct {
	pkg      string
	owned    hubCrates
	dropCall bool
}

func setCargoAttrs(r *rule.Rule, manifest *cargoManifest, includeDev bool, used, libNames map[string]bool, owned hubCrates, exact bool) cargoDeps {
	external := hasExternal(manifest.normalDeps) || (includeDev && hasExternal(manifest.devDeps))
	picked, _, _ := externalDepsUsed(manifest, includeDev, used, libNames)
	deps := crateDepsCall{call: cargoCall("all_crate_deps", includeDev), external: external, unused: len(picked) == 0, exact: exact, owned: owned}
	r.SetAttr("deps", deps)
	setAliasesAttr(r, manifest, cargoCall("aliases", includeDev))
	return cargoDeps{owned: owned, dropCall: deps.dropsHandCall()}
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
	if len(picked) == 0 || targeted || (all && !follow) {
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

func setScriptAttrs(r *rule.Rule, manifest *cargoManifest) {
	if hasExternal(manifest.buildDeps) {
		call := cargoBuildCall()
		call.name = "all_crate_deps"
		r.SetAttr("deps", crateDepsCall{call: call, external: true})
	}
	setAliasesAttr(r, manifest, cargoBuildCall())
}

// setAliasesAttr sets aliases only for renamed or path dependencies.
func setAliasesAttr(r *rule.Rule, manifest *cargoManifest, call cargoCallExpr) {
	for _, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps, manifest.buildDeps} {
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
		if _, mapped := lookupOverride(c, name); mapped || common.MatchingIgnore(c, languageName, name) != nil {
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

func (l *rustLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw interface{}, from label.Label) {
	imports, ok := raw.(targetImports)
	if !ok {
		return
	}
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
		if crate, ok := imports.renames[name]; ok {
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
	for _, name := range all {
		spec := resolve.ImportSpec{Lang: languageName, Imp: name}
		if override, found := resolve.FindRuleWithOverride(c, spec, languageName); found {
			if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
				ignore.MarkUsed(from.Pkg)
				l.fail(common.InPackage(from.Pkg), "rust: %s: import %q has both an exact resolve mapping and ignore", from, name)
				continue
			}
			addDep(name, override.Rel(from.Repo, from.Pkg).String())
			continue
		}
		if imports.deferred[name] {
			if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
				ignore.MarkUsed(from.Pkg)
				continue
			}
		}
		matches := lookup(name)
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
			if builtinCrate(c, name) {
				deps[builtinLabel(c, from, name)] = true
				continue
			}
			if imports.libNames[name] {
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
			l.errors = append(l.errors, common.UnresolvedImportError(c, "rust", from, name, "add a local crate, Cargo mapping, or exact # gazelle:resolve"))
		default:
			l.errors = append(l.errors, common.AmbiguousImportError(c, "rust", from, name, formatMatches(matches)))
		}
	}
	softRefs := append(append([]string{}, imports.mirrorPaths...), imports.pathRefs...)
	if r.Kind() == testKind {
		softRefs = append(softRefs, imports.pathRefsTest...)
	}
	for _, name := range softRefs {
		if ignore := common.MatchingIgnore(c, languageName, name); ignore != nil {
			ignore.MarkUsed(from.Pkg)
			continue
		}
		spec := resolve.ImportSpec{Lang: languageName, Imp: name}
		if override, found := resolve.FindRuleWithOverride(c, spec, languageName); found {
			addDep(name, override.Rel(from.Repo, from.Pkg).String())
			continue
		}
		if matches := lookup(name); len(matches) == 1 && matches[0].Label != from {
			addDep(name, matches[0].Label.Rel(from.Repo, from.Pkg).String())
			noteAlias(name, matches[0])
		}
	}
	for _, dep := range imports.inheritedDeps {
		if pkg, target, ok := splitDepLabel(dep, from); ok && pkg == from.Pkg {
			addLocalDep(deps, from, target)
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
	for dep := range androidDeps {
		if deps[dep] {
			delete(androidDeps, dep)
		}
	}
	platform := make(map[string][]string)
	for constraint, set := range platformDeps {
		for dep := range set {
			if deps[dep] {
				delete(set, dep)
			}
		}
		if len(set) > 0 {
			platform[constraint] = sortedKeys(set)
		}
	}
	labels := sortedKeys(deps)
	android := sortedKeys(androidDeps)
	if len(labels) == 0 && len(android) == 0 && len(platform) == 0 {
		return
	}
	policy := imports.cargoDeps
	policy.pkg = from.Pkg
	if len(android) > 0 || len(platform) > 0 {
		switch existing := r.Attr("deps"); existing.(type) {
		case nil:
			r.SetAttr("deps", depsConcatExpr{extra: labels, android: android, platform: platform, policy: policy})
		case *bzl.ListExpr:
			r.SetAttr("deps", depsConcatExpr{extra: unionStrings(r.AttrStrings("deps"), labels), android: android, platform: platform, policy: policy})
		default:
			r.SetAttr("deps", depsConcatExpr{base: existing, extra: labels, android: android, platform: platform, policy: policy})
		}
		return
	}
	switch existing := r.Attr("deps"); existing.(type) {
	case nil:
		r.SetAttr("deps", selectKeepingList{items: labels})
	case *bzl.ListExpr:
		r.SetAttr("deps", depsConcatExpr{extra: unionStrings(r.AttrStrings("deps"), labels), policy: policy})
	default:
		r.SetAttr("deps", depsConcatExpr{base: existing, extra: labels, policy: policy})
	}
}

func sortedKeys(m map[string]bool) []string {
	out := make([]string, 0, len(m))
	for k := range m {
		out = append(out, k)
	}
	sort.Strings(out)
	return out
}

func addLocalDep(deps map[string]bool, from label.Label, name string) {
	for dep := range deps {
		if pkg, target, ok := splitDepLabel(dep, from); ok && pkg == from.Pkg && target == name {
			delete(deps, dep)
		}
	}
	deps[":"+name] = true
}

func splitDepLabel(dep string, from label.Label) (string, string, bool) {
	rest := dep
	if strings.HasPrefix(rest, "@") {
		repo, after, found := strings.Cut(rest[1:], "//")
		if !found || (repo != "" && repo != from.Repo) {
			return "", "", false
		}
		rest = "//" + after
	}
	if strings.HasPrefix(rest, ":") {
		return from.Pkg, rest[1:], true
	}
	pkgTarget := strings.TrimPrefix(rest, "//")
	pkg, target, found := strings.Cut(pkgTarget, ":")
	if !found {
		if i := strings.LastIndex(pkg, "/"); i >= 0 {
			return pkg, pkg[i+1:], true
		}
		return pkg, pkg, true
	}
	return pkg, target, true
}

func unionStrings(a, b []string) []string { return common.UnionStrings(a, b) }

func formatMatches(matches []resolve.FindResult) string { return common.FormatMatches(matches) }
