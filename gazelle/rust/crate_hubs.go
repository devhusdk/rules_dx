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
	workspace, root, err := l.resolveWorkspaceRoot(c.RepoRoot, rel, manifest)
	if err != nil {
		return "", err
	}
	if root == nil {
		workspace = rel
	}
	hubs, err := hubsOf(c, workspace)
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
			names = append(names, hub.Name)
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
			return apparent, nil
		}
	}
	return hub, nil
}

func (l *rustLang) workspaceCrate(c *config.Config, pkg, name string) ([]string, error) {
	if c.RepoRoot == "" {
		return nil, nil
	}
	for dir := range common.Ancestors(pkg) {
		hubs, err := hubsOf(c, dir)
		if err != nil {
			return nil, err
		}
		if len(hubs) == 0 {
			manifest, manifestErr := l.cargoManifestAt(c.RepoRoot, dir)
			if manifestErr != nil {
				return nil, manifestErr
			}
			if manifest != nil && manifest.workspaceRoot {
				return nil, nil
			}
			continue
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
