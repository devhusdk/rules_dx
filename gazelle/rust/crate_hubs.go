package rust

import (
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

func loadedHub(f *rule.File) string {
	if f != nil {
		for _, load := range f.Loads {
			if hub, ok := crateDataHub(load); ok {
				return hub
			}
		}
	}
	return ""
}

func (l *rustLang) hubForPackage(c *config.Config, f *rule.File, rel string, manifest *cargoManifest) (string, error) {
	if hub := cratesHub(c); hub != "" {
		return hub, nil
	}
	loaded := loadedHub(f)
	workspace, hubs, err := l.hubsForManifest(c, rel, manifest)
	if err != nil {
		return "", err
	}
	all, err := common.CargoHubs(c.RepoRoot)
	if err != nil {
		return "", err
	}
	imported := common.ModuleRepos(c.RepoRoot)
	tagged := func(repo string) bool {
		return slices.ContainsFunc(all, func(hub common.CargoHub) bool { return hub.Repo == repo })
	}
	if loaded != "" {
		// A hub without a from_cargo tag, such as one of another extension, is a choice that the tags cannot check.
		covers := slices.ContainsFunc(hubs, func(hub common.CargoHub) bool { return hub.Repo == loaded })
		if covers || imported[loaded] && !tagged(loaded) {
			return loaded, nil
		}
	}
	if len(hubs) == 1 {
		return hubs[0].Repo, hubs[0].Imported()
	}
	if len(hubs) > 1 {
		names := make([]string, 0, len(hubs))
		for _, hub := range hubs {
			if importErr := hub.Imported(); importErr != nil {
				return "", importErr
			}
			names = append(names, hub.Repo)
		}
		slices.Sort(names)
		return "", fmt.Errorf("the crate hubs [%s] all use this Cargo workspace; choose one with \"# gazelle:%s <repo>\"", strings.Join(names, ", "), cratesHubDirective)
	}
	hub, known := loaded, false
	if hub == "" {
		hub = common.HubName("cargo")
		if c.ModuleToApparentName != nil {
			if apparent := c.ModuleToApparentName(hub); apparent != "" {
				hub, known = apparent, true
			}
		}
	}
	if len(manifest.normalDeps)+len(manifest.devDeps)+len(manifest.buildDeps) == 0 {
		return hub, nil
	}
	problem := ""
	switch {
	case tagged(hub):
		problem = fmt.Sprintf("@%s uses another one", hub)
	case !known && !imported[hub]:
		problem = fmt.Sprintf("MODULE.bazel does not import @%s", hub)
	default:
		return hub, nil
	}
	return "", fmt.Errorf("no from_cargo tag in MODULE.bazel uses the Cargo workspace %q, and %s; add a from_cargo tag, or choose a hub with \"# gazelle:%s <repo>\"", "//"+workspace, problem, cratesHubDirective)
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
func (l *rustLang) listedCrates(c *config.Config, from label.Label, imports targetImports, crate string) []string {
	if !imports.noManifest {
		return nil
	}
	listed := externalsNaming(from, slices.Concat(imports.listed, imports.fixedDeps), crate)
	if len(listed) == 0 {
		listed = externalsNaming(from, imports.testedDeps, crate)
	}
	if len(listed) == 0 {
		return nil
	}
	// Without a readable hub nothing can be stale, and the listed label needs no hub.
	locked, err := l.workspaceCrate(c, from.Pkg, crate)
	if err != nil {
		return listed
	}
	return slices.DeleteFunc(listed, func(dep string) bool {
		target := crateTarget(from, dep)
		sameHub := false
		for _, choice := range locked {
			other := crateTarget(from, choice)
			if other == target {
				return false
			}
			sameHub = sameHub || other.Repo == target.Repo
		}
		return sameHub && (slices.Contains(imports.writtenDeps, dep) || !slices.Contains(imports.listed, dep) && !slices.Contains(imports.fixedDeps, dep))
	})
}
