package rust

import (
	"fmt"
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func hubsOf(c *config.Config, workspace string) ([]common.CargoHub, error) {
	if c == nil || c.RepoRoot == "" {
		return nil, nil
	}
	all, err := common.CargoHubs(c.RepoRoot)
	if err != nil {
		return nil, err
	}
	chosen := cratesHub(c)
	var hubs []common.CargoHub
	for _, hub := range all {
		if hub.Workspace == workspace && (chosen == "" || hub.Repo == chosen) {
			hubs = append(hubs, hub)
		}
	}
	return hubs, nil
}

func (l *rustLang) hubsForManifest(c *config.Config, rel string, manifest *cargoManifest) (string, []common.CargoHub, error) {
	workspace, root, err := l.resolveWorkspaceRoot(c.RepoRoot, rel, manifest)
	if err != nil {
		return "", nil, err
	}
	if root == nil {
		workspace = rel
	}
	hubs, err := hubsOf(c, workspace)
	return workspace, hubs, err
}

func loadedHubs(f *rule.File) []string {
	var hubs []string
	if f != nil {
		for _, load := range f.Loads {
			if hub, ok := crateDataHub(load); ok {
				hubs = append(hubs, hub)
			}
		}
	}
	return hubs
}

// packageHub is the crate hub of a Cargo package. Gazelle owns the labels into the hubs in owned, and labels into any
// other hub are the user's. A problem counts only when the generated rules load something from the hub.
type packageHub struct {
	repo    string
	owned   []string
	problem error
}

func (l *rustLang) hubForPackage(c *config.Config, f *rule.File, rel string, manifest *cargoManifest) packageHub {
	loaded := loadedHubs(f)
	found := func(repo string, problem error, others ...string) packageHub {
		return packageHub{repo: repo, owned: slices.Concat([]string{repo}, loaded, others), problem: problem}
	}
	if hub := cratesHub(c); hub != "" {
		return found(hub, nil)
	}
	fallback, known := "", false
	if len(loaded) > 0 {
		fallback = loaded[0]
	} else {
		fallback = common.HubName("cargo")
		if c.ModuleToApparentName != nil {
			if apparent := c.ModuleToApparentName(fallback); apparent != "" {
				fallback, known = apparent, true
			}
		}
	}
	workspace, hubs, err := l.hubsForManifest(c, rel, manifest)
	if err != nil {
		return found(fallback, err)
	}
	all, err := common.CargoHubs(c.RepoRoot)
	if err != nil {
		return found(fallback, err)
	}
	imported := common.ModuleRepos(c.RepoRoot)
	tagged := slices.ContainsFunc(all, func(hub common.CargoHub) bool { return hub.Repo == fallback })
	if len(loaded) > 0 {
		// A hub without a from_cargo tag, such as one of another extension, is a choice that the tags cannot check.
		covers := slices.ContainsFunc(hubs, func(hub common.CargoHub) bool { return hub.Repo == fallback })
		if covers || imported[fallback] && !tagged {
			return found(fallback, nil)
		}
	}
	if len(hubs) > 0 {
		names := make([]string, len(hubs))
		for i, hub := range hubs {
			names[i] = hub.Repo
			if importErr := hub.Imported(); importErr != nil {
				return found(hub.Name, importErr)
			}
		}
		if len(names) == 1 {
			return found(names[0], nil)
		}
		slices.Sort(names)
		return found(names[0], fmt.Errorf("the crate hubs [%s] all use this Cargo workspace; choose one with \"# gazelle:%s <repo>\"", strings.Join(names, ", "), cratesHubDirective), names...)
	}
	problem := ""
	switch {
	case tagged:
		problem = fmt.Sprintf("@%s uses another one", fallback)
	case !known && !imported[fallback]:
		problem = fmt.Sprintf("MODULE.bazel does not import @%s", fallback)
	default:
		return found(fallback, nil)
	}
	lockPath := path.Join(workspace, cargoLockFile)
	lock, err := l.cargoLockAt(c.RepoRoot, lockPath)
	if err != nil {
		return found(fallback, err)
	}
	if lock == nil {
		return found(fallback, fmt.Errorf("the Cargo workspace %q has no %s; run dx generate --apply to create it and its crate hub", "//"+workspace, lockPath))
	}
	return found(fallback, fmt.Errorf("no from_cargo tag in MODULE.bazel uses the Cargo workspace %q, and %s; add a from_cargo tag, or choose a hub with \"# gazelle:%s <repo>\"", "//"+workspace, problem, cratesHubDirective))
}

// hubsForFolder returns the hubs of the Cargo workspace around pkg, a package without a Cargo.toml. The workspace may
// exclude pkg while it covers the nearest Cargo.toml above it.
func (l *rustLang) hubsForFolder(c *config.Config, pkg string) ([]common.CargoHub, error) {
	for dir := range common.Ancestors(pkg) {
		manifest, err := l.cargoManifestAt(c.RepoRoot, dir)
		if err != nil {
			return nil, err
		}
		if manifest == nil {
			continue
		}
		if manifest.workspacePath != "" || dir == pkg {
			_, hubs, hubsErr := l.hubsForManifest(c, dir, manifest)
			return hubs, hubsErr
		}
		workspace, root, err := l.resolveWorkspaceRoot(c.RepoRoot, pkg, &cargoManifest{})
		if err != nil {
			return nil, err
		}
		if root == nil {
			if manifest.workspaceRoot {
				return nil, nil
			}
			workspace = dir
		}
		return hubsOf(c, workspace)
	}
	return nil, nil
}

func (l *rustLang) workspaceCrate(c *config.Config, pkg, name string) ([]string, error) {
	if c.RepoRoot == "" {
		return nil, nil
	}
	hubs, err := l.hubsForFolder(c, pkg)
	if err != nil {
		return nil, err
	}
	var labels []string
	for _, hub := range hubs {
		lock, lockErr := l.cargoLockAt(c.RepoRoot, hub.Lock)
		if lockErr != nil {
			return nil, lockErr
		}
		if lock == nil {
			return nil, fmt.Errorf("rust: the crate hub %q reads %s, which does not exist", hub.Name, hub.Lock)
		}
		found := lock.memberCrates(hub.Repo)[name]
		if len(found) == 0 {
			continue
		}
		if importErr := hub.Imported(); importErr != nil {
			return nil, importErr
		}
		labels = append(labels, found...)
	}
	return labels, nil
}

// crateTarget makes the root alias @hub//:name and the package @hub//name of a crate equal.
func crateTarget(from label.Label, dep string) label.Label {
	target := common.CanonicalLabel(from, dep)
	if target.Repo != "" && target.Pkg == "" {
		target.Pkg = target.Name
	}
	return target
}

func cratePackage(name string) string {
	for i := range len(name) {
		if name[i] == '-' && isLockVersion(name[i+1:]) {
			return name[:i]
		}
	}
	return name
}

func crateOf(target label.Label) string {
	return crateNameEscaper.Replace(cratePackage(target.Name))
}

func labelNamesCrate(from label.Label, dep, crate string) bool {
	name := cratePackage(common.CanonicalLabel(from, dep).Name)
	return strings.ReplaceAll(name, "-", "_") == crate || strings.ReplaceAll(name, "-", "") == crate
}

// externalsNaming returns one label for each external target in deps that provides the crate.
func externalsNaming(from label.Label, deps []string, crate string, taken func(label.Label) bool) []string {
	seen := make(map[label.Label]bool)
	var out []string
	for _, dep := range deps {
		if target := crateTarget(from, dep); target.Repo != "" && labelNamesCrate(from, dep, crate) && !seen[target] && !taken(target) {
			seen[target] = true
			out = append(out, dep)
		}
	}
	return out
}

// listedCrates returns the labels of other repositories that the rule already lists for the crate. The user may have
// chosen them on purpose, so they win over every other source of the crate.
func listedCrates(from label.Label, imports targetImports, crate string, taken func(label.Label) bool) []string {
	if !imports.noManifest {
		return nil
	}
	if listed := externalsNaming(from, slices.Concat(imports.listed, imports.fixedDeps, imports.inheritedDeps), crate, taken); len(listed) > 0 {
		return listed
	}
	return externalsNaming(from, imports.testedDeps, crate, taken)
}

type testedLibrary struct {
	file      *rule.File
	made, old *rule.Rule
	inherit   bool
}

func testedBy(file *rule.File, gen []*rule.Rule, test, compiled *rule.Rule) *testedLibrary {
	crate, local := common.LocalSource(file.Pkg, test.AttrString("crate"))
	for _, r := range gen {
		if compiled != nil && r.Name() == compiled.Name() || local && crate == r.Name() {
			return &testedLibrary{file: file, made: r, old: matchingRule(file.Rules, r), inherit: compiled != nil}
		}
	}
	if compiled == nil {
		return nil
	}
	return &testedLibrary{file: file, old: compiled, inherit: true}
}

func (library *testedLibrary) depsAfterThisRun() (deps bzl.Expr, kept bool) {
	old := library.old
	if old == nil {
		return library.made.Attr("deps"), false
	}
	if kept = old.ShouldKeep() || keptAttr(old, "deps"); kept || library.made == nil {
		return old.Attr("deps"), kept
	}
	if len(splitDeps(library.file, old.Attr("deps")).unread) > 0 {
		return old.Attr("deps"), false
	}
	merged := rule.NewRule(old.Kind(), old.Name())
	if written := old.Attr("deps"); written != nil {
		merged.SetAttr("deps", written)
	}
	rule.MergeRules(library.made, merged, map[string]bool{"deps": true}, library.file.Path)
	return merged.Attr("deps"), false
}

func (library *testedLibrary) depsDroppedInThisRun(left handDeps, stale func(string) bool) []string {
	if library.old == nil {
		return nil
	}
	var dropped []string
	for _, item := range splitDeps(library.file, library.old.Attr("deps")).items {
		if !stale(item.Value) && !slices.ContainsFunc(left.items, func(other *bzl.StringExpr) bool { return other.Value == item.Value }) {
			dropped = append(dropped, item.Value)
		}
	}
	return dropped
}

func resolvesTo(c *config.Config, name string, target label.Label) bool {
	override, found := peekOverride(c, name)
	return found && crateTarget(label.NoLabel, override.String()) == target
}

func namesInUse(c *config.Config, target label.Label) []string {
	return slices.DeleteFunc(slices.Clone(mappedImports(c)[target]), func(name string) bool { return name != "" && !resolvesTo(c, name, target) })
}

func useLinesTo(c *config.Config, target label.Label) {
	for _, name := range namesInUse(c, target) {
		if name != "" {
			useOverride(c, name)
			continue
		}
		common.UseRegexpsTo(c, languageName, func(dep label.Label) bool { return crateTarget(label.NoLabel, dep.String()) == target })
	}
}

func neverTaken(label.Label) bool { return false }

func (imports *targetImports) names(test bool) []string {
	names := slices.Concat(imports.production, imports.mirrorPaths, imports.pathRefs)
	if test {
		names = slices.Concat(names, imports.test, imports.pathRefsTest)
	}
	return names
}

func (imports *targetImports) takenByAnotherName(c *config.Config, test bool) func(label.Label) bool {
	names := slices.Concat(imports.names(test), imports.libraryUses, imports.libraryRefs)
	return func(target label.Label) bool {
		return slices.ContainsFunc(names, func(name string) bool {
			if labelNamesCrate(label.NoLabel, target.String(), name) || !resolvesTo(c, name, target) {
				return false
			}
			useOverride(c, name)
			return true
		})
	}
}

func mappedToAnotherName(c *config.Config) func(label.Label) bool {
	return func(target label.Label) bool {
		return slices.ContainsFunc(namesInUse(c, target), func(name string) bool { return !labelNamesCrate(label.NoLabel, target.String(), name) })
	}
}

func (imports *targetImports) mappedCrates(c *config.Config, test bool) []string {
	var crates []string
	for _, name := range imports.names(test) {
		if target, found := useOverride(c, name); found && target.Repo != "" {
			crates = append(crates, target.String())
		}
	}
	return crates
}

func linesForMappedCrate(c *config.Config, name string) []string {
	var lines []string
	for target := range mappedImports(c) {
		if target.Repo != "" && labelNamesCrate(label.NoLabel, target.String(), name) && len(namesInUse(c, target)) > 0 {
			lines = append(lines, fmt.Sprintf("\"# gazelle:resolve rust %s %s\"", name, target))
		}
	}
	slices.Sort(lines)
	return lines
}

func provides(c *config.Config, target label.Label, name string, taken func(label.Label) bool) bool {
	if _, found := useOverride(c, name); found {
		return resolvesTo(c, name, target)
	}
	return labelNamesCrate(label.NoLabel, target.String(), name) && !taken(target)
}

func (l *rustLang) successors(c *config.Config, f *rule.File, from label.Label) func(dep, other string, test *targetImports) bool {
	hubs := setOf(append(loadedHubs(f), cratesHub(c)))
	if c.RepoRoot != "" {
		// The import that needs a hub reports the error.
		if tagged, err := common.CargoHubs(c.RepoRoot); err == nil {
			for _, hub := range tagged {
				hubs[hub.Repo] = true
			}
		}
	}
	return func(dep, other string, test *targetImports) bool {
		old, successor := crateTarget(from, dep), crateTarget(from, other)
		for _, target := range []label.Label{old, successor} {
			if target.Repo == "" || !hubs[target.Repo] || target.Pkg != target.Name {
				return false
			}
		}
		if old == successor {
			return common.CanonicalLabel(from, dep) != common.CanonicalLabel(from, other)
		}
		if cratePackage(old.Name) != cratePackage(successor.Name) {
			return false
		}
		names := mappedImports(c)[old]
		useLinesTo(c, old)
		common.UseExactLinesTo(c, languageName, func(dep label.Label) bool { return crateTarget(label.NoLabel, dep.String()) == old })
		if len(names) == 0 {
			names = []string{crateOf(old)}
		}
		shadowed := slices.DeleteFunc(slices.Concat(test.shadowedRefs, test.shadowedTest), func(name string) bool {
			_, found := peekOverride(c, name)
			return !found
		})
		taken, mappedAway := test.takenByAnotherName(c, true), mappedToAnotherName(c)
		mapped := func(target label.Label) bool {
			if !mappedAway(target) {
				return false
			}
			useLinesTo(c, target)
			return true
		}
		return !slices.ContainsFunc(slices.Concat(names, test.names(true), shadowed), func(name string) bool {
			return name != "" && provides(c, old, name, taken) && !provides(c, successor, name, mapped)
		})
	}
}

func (imports *targetImports) followLibrary(library *testedLibrary, succeeds func(dep, other string, test *targetImports) bool, stale func(string) bool, fixed []string) {
	deps, kept := library.depsAfterThisRun()
	hand := splitDeps(library.file, deps)
	if !library.inherit {
		imports.testedFixed = hand.fixedLabels(library.file)
	}
	for _, item := range hand.items {
		if kept || rule.ShouldKeep(item) || !imports.cargoDeps.owned.owns(item.Value) && !stale(item.Value) {
			imports.testedDeps = append(imports.testedDeps, item.Value)
		}
	}
	slices.Sort(imports.testedDeps)
	imports.droppedDeps = library.depsDroppedInThisRun(hand, stale)
	otherLabel := func(others []string) func(string) bool {
		return func(dep string) bool {
			return slices.ContainsFunc(others, func(other string) bool { return succeeds(dep, other, imports) })
		}
	}
	imports.testedDeps = slices.DeleteFunc(imports.testedDeps, otherLabel(fixed))
	if library.inherit {
		imports.inheritedDeps = imports.testedDeps
	}
	replaced := otherLabel(imports.testedDeps)
	for _, dep := range imports.listed {
		if !slices.Contains(fixed, dep) && replaced(dep) {
			imports.cargoDeps.replaced = append(imports.cargoDeps.replaced, dep)
		}
	}
	gone := func(dep string) bool { return slices.Contains(imports.cargoDeps.replaced, dep) }
	imports.listed = slices.DeleteFunc(imports.listed, gone)
	imports.writtenDeps = slices.DeleteFunc(imports.writtenDeps, gone)
}

// staleCrates returns a check for labels into the hubs of the workspace around pkg that their lock no longer offers.
func (l *rustLang) staleCrates(c *config.Config, pkg string) func(dep string) bool {
	hubs, err := l.hubsForFolder(c, pkg)
	if err != nil {
		// The import that needs a hub reports this. Without a readable hub nothing is stale.
		return func(string) bool { return false }
	}
	from := label.New("", pkg, "")
	return func(dep string) bool {
		target := crateTarget(from, dep)
		return target.Repo != "" && target.Pkg == target.Name && slices.ContainsFunc(hubs, func(hub common.CargoHub) bool {
			if hub.Repo != target.Repo {
				return false
			}
			lock, lockErr := l.cargoLockAt(c.RepoRoot, hub.Lock)
			return lockErr == nil && lock != nil && !lock.offers(target.Name)
		})
	}
}
