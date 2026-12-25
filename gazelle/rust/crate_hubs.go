package rust

import (
	"cmp"
	"fmt"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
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
		if manifest.workspacePath != "" {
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

func labelNamesCrate(from label.Label, dep, crate string) bool {
	name := cratePackage(common.CanonicalLabel(from, dep).Name)
	return strings.ReplaceAll(name, "-", "_") == crate || strings.ReplaceAll(name, "-", "") == crate
}

// externalsNaming returns one label for each external target in deps that provides the crate.
func externalsNaming(from label.Label, deps []string, crate string) []string {
	seen := make(map[label.Label]bool)
	var out []string
	for _, dep := range deps {
		if target := crateTarget(from, dep); target.Repo != "" && labelNamesCrate(from, dep, crate) && !seen[target] {
			seen[target] = true
			out = append(out, dep)
		}
	}
	return out
}

// listedCrates returns the labels of other repositories that the rule already lists for the crate. The user may have
// chosen them on purpose, so they win over every other source of the crate.
func listedCrates(from label.Label, imports targetImports, crate string) []string {
	if !imports.noManifest {
		return nil
	}
	if listed := externalsNaming(from, slices.Concat(imports.listed, imports.fixedDeps), crate); len(listed) > 0 {
		return listed
	}
	return externalsNaming(from, imports.testedDeps, crate)
}

// sameCrates returns a check for two different labels of one crate. Only a label into a crate hub names a crate.
func (l *rustLang) sameCrates(c *config.Config, f *rule.File, from label.Label) func(a, b string) bool {
	locks := make(map[string]*cargoLock)
	for _, repo := range append(loadedHubs(f), cratesHub(c)) {
		locks[repo] = nil
	}
	if c.RepoRoot != "" {
		// The import that needs a hub or a lock reports the errors.
		if hubs, err := common.CargoHubs(c.RepoRoot); err == nil {
			for _, hub := range hubs {
				locks[hub.Repo] = nil
				if lock, lockErr := l.cargoLockAt(c.RepoRoot, hub.Lock); lockErr == nil {
					locks[hub.Repo] = lock
				}
			}
		}
	}
	return func(a, b string) bool {
		one, other := crateTarget(from, a), crateTarget(from, b)
		for _, target := range []label.Label{one, other} {
			if _, hub := locks[target.Repo]; !hub || target.Repo == "" || target.Pkg != target.Name {
				return false
			}
		}
		if one == other {
			return common.CanonicalLabel(from, a) != common.CanonicalLabel(from, b)
		}
		name, otherName := cratePackage(one.Name), cratePackage(other.Name)
		if name != otherName {
			return false
		}
		version, otherVersion := strings.TrimPrefix(one.Name, name), strings.TrimPrefix(other.Name, name)
		if one.Repo == other.Repo {
			plain := locks[one.Repo].plainVersion(name)
			version, otherVersion = cmp.Or(version, plain), cmp.Or(otherVersion, plain)
		}
		// The plain names of two hubs stand for the version that each hub locks, so they are the same crate.
		return version == "" || otherVersion == "" || version == otherVersion
	}
}

// followLibrary leaves a unit test one label for each crate that its library lists too: the label of the library, or the
// one in fixed, the labels of the test that Gazelle cannot change.
func (imports *targetImports) followLibrary(same func(a, b string) bool, fixed []string) {
	otherLabel := func(others []string) func(string) bool {
		return func(dep string) bool {
			return slices.ContainsFunc(others, func(other string) bool { return same(dep, other) })
		}
	}
	imports.testedDeps = slices.DeleteFunc(slices.Clone(imports.testedDeps), otherLabel(fixed))
	imports.inheritedDeps = slices.DeleteFunc(slices.Clone(imports.inheritedDeps), otherLabel(fixed))
	replaced := otherLabel(slices.Concat(imports.testedDeps, imports.testedFixed))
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
