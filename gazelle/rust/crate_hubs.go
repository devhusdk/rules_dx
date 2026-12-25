package rust

import (
	"fmt"
	"slices"
	"strings"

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

func (l *rustLang) hubForPackage(c *config.Config, f *rule.File, rel string, manifest *cargoManifest) (string, error) {
	if hub := cratesHub(c); hub != "" {
		return hub, nil
	}
	loaded := ""
	if f != nil {
		for _, load := range f.Loads {
			if hub, ok := crateDataHub(load); ok {
				loaded = hub
				break
			}
		}
	}
	workspace, hubs, err := l.hubsForManifest(c, rel, manifest)
	if err != nil {
		return "", err
	}
	if len(hubs) == 1 {
		return hubs[0].Repo, hubs[0].Imported()
	}
	if len(hubs) > 1 {
		names := make([]string, 0, len(hubs))
		for _, hub := range hubs {
			if hub.Repo == loaded && loaded != "" {
				return loaded, nil
			}
			if importErr := hub.Imported(); importErr != nil {
				return "", importErr
			}
			names = append(names, hub.Repo)
		}
		slices.Sort(names)
		return "", fmt.Errorf("the crate hubs [%s] all use this Cargo workspace; choose one with \"# gazelle:%s <repo>\"", strings.Join(names, ", "), cratesHubDirective)
	}
	if loaded != "" {
		return loaded, nil
	}
	hub := common.HubName("cargo")
	if c.ModuleToApparentName != nil {
		if apparent := c.ModuleToApparentName(hub); apparent != "" {
			hub = apparent
		}
	}
	if len(manifestHubCrates(hub, manifest).packages) == 0 {
		return hub, nil
	}
	all, err := common.CargoHubs(c.RepoRoot)
	if err != nil {
		return "", err
	}
	if slices.ContainsFunc(all, func(other common.CargoHub) bool { return other.Repo == hub && other.Workspace != workspace }) {
		return "", fmt.Errorf("no from_cargo tag in MODULE.bazel uses this Cargo workspace, and @%s uses another one; add a from_cargo tag, or choose a hub with \"# gazelle:%s <repo>\"", hub, cratesHubDirective)
	}
	return hub, nil
}

func (l *rustLang) workspaceCrate(c *config.Config, pkg, name string) ([]string, error) {
	if c.RepoRoot == "" {
		return nil, nil
	}
	for dir := range common.Ancestors(pkg) {
		manifest, err := l.cargoManifestAt(c.RepoRoot, dir)
		if err != nil {
			return nil, err
		}
		if manifest == nil {
			continue
		}
		_, hubs, err := l.hubsForManifest(c, dir, manifest)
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
	return nil, nil
}
