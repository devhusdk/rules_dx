package rust

import (
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"
)

type featureDep struct {
	key       string
	path      string
	workspace bool
	features  []string
}

func featureDeps(depFields map[string]map[string]map[string]*cargoDepEntry, tables ...string) []featureDep {
	var out []featureDep
	for _, table := range tables {
		for _, key := range slices.Sorted(maps.Keys(depFields[table])) {
			entry := depFields[table][key][""]
			if entry == nil {
				continue
			}
			dep := featureDep{key: key, features: entry.features, workspace: entry.workspace != nil && *entry.workspace}
			if entry.depPath != nil {
				dep.path = *entry.depPath
			}
			out = append(out, dep)
		}
	}
	return out
}

func closeFeatures(table map[string][]string, seeds ...string) map[string]bool {
	enabled := make(map[string]bool)
	pending := slices.Clone(seeds)
	for len(pending) > 0 {
		feature := pending[0]
		pending = pending[1:]
		if enabled[feature] {
			continue
		}
		enabled[feature] = true
		pending = append(pending, table[feature]...)
		if dep, _, ofDep := strings.Cut(feature, "/"); ofDep && !strings.HasSuffix(dep, "?") {
			pending = append(pending, dep)
		}
	}
	return enabled
}

func selfFeatures(packageName string, devDeps []featureDep) []string {
	var out []string
	for _, dep := range devDeps {
		if dep.key == packageName || dep.path != "" && path.Clean(dep.path) == "." {
			out = append(out, dep.features...)
		}
	}
	return out
}

func (m *cargoManifest) setTestCfgs(enabled map[string]bool) {
	seeds := slices.Concat(slices.Sorted(maps.Keys(enabled)), m.selfDevCfgs)
	m.testCfgs = m.declaredOf(closeFeatures(m.featureTable, seeds...))
}

func requestedOf(enabled map[string]bool, key string) []string {
	var out []string
	for feature := range enabled {
		if dep, requested, ofDep := strings.Cut(feature, "/"); ofDep && strings.TrimSuffix(dep, "?") == key {
			out = append(out, requested)
		}
	}
	slices.Sort(out)
	return out
}

type featureWorkspace struct {
	l        *rustLang
	repoRoot string
	rootRel  string
	root     *cargoManifest
	members  map[string]*cargoManifest
}

func (w *featureWorkspace) add(rel string) error {
	if _, seen := w.members[rel]; seen || escapesRepo(rel) {
		return nil
	}
	if w.rootRel != "" && rel != w.rootRel && !strings.HasPrefix(rel, w.rootRel+"/") || rel != w.rootRel && w.root.excludes(w.rootRel, rel) {
		return nil
	}
	member, err := w.l.cargoManifestAt(w.repoRoot, rel)
	if err != nil || member == nil {
		return err
	}
	w.members[rel] = member
	for _, dep := range member.pathDeps {
		if target, ok := w.target(rel, dep); ok {
			if addErr := w.add(target); addErr != nil {
				return addErr
			}
		}
	}
	return nil
}

func (w *featureWorkspace) target(rel string, dep featureDep) (string, bool) {
	if dep.workspace {
		shared, ok := w.root.sharedDep(dep.key)
		if !ok || shared.path == "" {
			return "", false
		}
		return providerRelOf(w.rootRel, shared.path), true
	}
	if dep.path == "" {
		return "", false
	}
	return providerRelOf(rel, dep.path), true
}

func (m *cargoManifest) sharedDep(key string) (featureDep, bool) {
	i := slices.IndexFunc(m.sharedDeps, func(dep featureDep) bool { return dep.key == key })
	if i < 0 {
		return featureDep{}, false
	}
	return m.sharedDeps[i], true
}

func (w *featureWorkspace) load() error {
	if w.root.packageName != "" {
		if rootErr := w.add(w.rootRel); rootErr != nil {
			return rootErr
		}
	}
	base := filepath.Join(w.repoRoot, filepath.FromSlash(w.rootRel))
	for _, pattern := range w.root.workspaceMembers {
		dirs, err := filepath.Glob(filepath.Join(base, filepath.FromSlash(pattern)))
		if err != nil {
			return err
		}
		for _, dir := range dirs {
			rel, relErr := filepath.Rel(base, dir)
			if relErr != nil {
				return relErr
			}
			if addErr := w.add(providerRelOf(w.rootRel, filepath.ToSlash(rel))); addErr != nil {
				return addErr
			}
		}
	}
	return nil
}

func (w *featureWorkspace) unify(withDev bool) map[string]map[string]bool {
	seeds := make(map[string][]string, len(w.members))
	for rel := range w.members {
		seeds[rel] = []string{"default"}
	}
	enabled := make(map[string]map[string]bool, len(w.members))
	for changed := true; changed; {
		changed = false
		for _, rel := range slices.Sorted(maps.Keys(w.members)) {
			member := w.members[rel]
			enabled[rel] = closeFeatures(member.featureTable, seeds[rel]...)
			deps := member.activeDeps(enabled[rel])
			if withDev {
				deps = append(deps, member.devFeatureDeps...)
			}
			for _, dep := range deps {
				target, ok := w.target(rel, dep)
				if !ok || w.members[target] == nil {
					continue
				}
				wanted := slices.Concat(dep.features, requestedOf(enabled[rel], dep.key))
				if dep.workspace {
					shared, _ := w.root.sharedDep(dep.key)
					wanted = append(wanted, shared.features...)
				}
				for _, feature := range wanted {
					if !slices.Contains(seeds[target], feature) {
						seeds[target] = append(seeds[target], feature)
						changed = true
					}
				}
			}
		}
	}
	return enabled
}

func (m *cargoManifest) activeDeps(enabled map[string]bool) []featureDep {
	return slices.DeleteFunc(slices.Clone(m.builtDeps), func(dep featureDep) bool {
		return m.optionalDeps[dep.key] && !enabled[dep.key] && !enabled["dep:"+dep.key]
	})
}

func (w *featureWorkspace) changedByDev(built, tested map[string]map[string]bool) map[string]bool {
	changed := make(map[string]bool)
	for rel := range w.members {
		changed[rel] = !maps.Equal(built[rel], tested[rel])
	}
	for spread := true; spread; {
		spread = false
		for rel, member := range w.members {
			if changed[rel] {
				continue
			}
			for _, dep := range member.activeDeps(tested[rel]) {
				if target, ok := w.target(rel, dep); ok && changed[target] {
					changed[rel], spread = true, true
				}
			}
		}
	}
	return changed
}

func (l *rustLang) unifyFeatures(repoRoot, rel string, manifest *cargoManifest) error {
	rootRel, root, err := l.resolveWorkspaceRoot(repoRoot, rel, manifest)
	if err != nil {
		return err
	}
	if root == nil {
		manifest.devVariant = !slices.Equal(manifest.defaultCfgs, manifest.testCfgs)
		return nil
	}
	w := &featureWorkspace{l: l, repoRoot: repoRoot, rootRel: rootRel, root: root, members: make(map[string]*cargoManifest)}
	if loadErr := w.load(); loadErr != nil {
		return loadErr
	}
	built := w.unify(false)
	if enabled, ok := built[rel]; ok {
		tested := w.unify(true)
		manifest.defaultCfgs = manifest.declaredOf(enabled)
		manifest.testCfgs = manifest.declaredOf(tested[rel])
		manifest.devVariant = w.changedByDev(built, tested)[rel]
		manifest.markMissingFeatures(enabled)
	}
	return nil
}

func (m *cargoManifest) declaredOf(enabled map[string]bool) []string {
	var out []string
	for _, feature := range slices.Sorted(maps.Keys(enabled)) {
		if m.features[feature] {
			out = append(out, feature)
		}
	}
	return out
}
