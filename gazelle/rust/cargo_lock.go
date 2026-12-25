package rust

import (
	"fmt"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/pelletier/go-toml/v2"
)

const cargoLockFile = "Cargo.lock"

type cargoLock struct {
	Package []cargoLockPackage `toml:"package"`
}

type cargoLockPackage struct {
	Name         string   `toml:"name"`
	Version      string   `toml:"version"`
	Source       string   `toml:"source"`
	Dependencies []string `toml:"dependencies"`
}

type lockedCrate struct {
	version string
	sourced bool
	bare    bool
}

type lockedCrates map[string][]lockedCrate

func (l *rustLang) lockedCratesOf(repoRoot, rel string, manifest *cargoManifest) (lockedCrates, error) {
	rootRel, root, err := l.resolveWorkspaceRoot(repoRoot, rel, manifest)
	if err != nil {
		return nil, err
	}
	if root == nil {
		rootRel = rel
	}
	lock, err := l.cargoLockAt(repoRoot, path.Join(rootRel, cargoLockFile))
	if lock == nil {
		return nil, err
	}
	return lock.dependenciesOf(manifest.packageName), nil
}

func (l *rustLang) cargoLockAt(repoRoot, lockPath string) (*cargoLock, error) {
	if lock, ok := l.cargoLocks[lockPath]; ok {
		return lock, nil
	}
	content, err := common.ReadOptional(filepath.Join(repoRoot, filepath.FromSlash(lockPath)))
	if err != nil {
		return nil, fmt.Errorf("rust: %s: %w", lockPath, err)
	}
	var lock *cargoLock
	if content != nil {
		lock = &cargoLock{}
		if unmarshalErr := toml.Unmarshal(content, lock); unmarshalErr != nil {
			return nil, cargoTOMLError(lockPath, unmarshalErr)
		}
	}
	if l.cargoLocks == nil {
		l.cargoLocks = make(map[string]*cargoLock)
	}
	l.cargoLocks[lockPath] = lock
	return lock, nil
}

func (lock *cargoLock) dependenciesOf(packageName string) lockedCrates {
	memberVersions := lock.memberVersions()
	for _, pkg := range lock.Package {
		if pkg.Name != packageName || pkg.Source != "" {
			continue
		}
		locked := make(lockedCrates)
		for _, dep := range pkg.Dependencies {
			fields := strings.Fields(dep)
			if len(fields) == 0 {
				continue
			}
			crate := lockedCrate{sourced: len(fields) > 2}
			if len(fields) > 1 {
				crate.version = fields[1]
			}
			crate.bare = len(memberVersions[fields[0]]) == 1
			locked[fields[0]] = append(locked[fields[0]], crate)
		}
		return locked
	}
	return nil
}

func (lock *cargoLock) memberVersions() map[string]map[string]bool {
	versions := make(map[string]map[string]bool)
	for _, pkg := range lock.Package {
		if pkg.Source != "" {
			continue
		}
		for _, dep := range pkg.Dependencies {
			fields := strings.Fields(dep)
			if len(fields) == 0 {
				continue
			}
			version := ""
			if len(fields) > 1 {
				version = fields[1]
			}
			if versions[fields[0]] == nil {
				versions[fields[0]] = make(map[string]bool)
			}
			versions[fields[0]][version] = true
		}
	}
	return versions
}

func (locked lockedCrates) label(hub string, dep cargoDependency) (string, bool) {
	var match *lockedCrate
	for i, crate := range locked[dep.label] {
		if crate.version != "" && !versionReqSatisfied(crate.version, dep.version) {
			continue
		}
		if match != nil || crate.sourced {
			return "", false
		}
		match = &locked[dep.label][i]
	}
	switch {
	case match == nil:
		return "", false
	case match.version == "" || match.bare:
		return "@" + hub + "//" + dep.label, true
	default:
		return "@" + hub + "//" + dep.label + "-" + match.version, true
	}
}

func (lock *cargoLock) memberCrates(hub string) map[string][]string {
	external := make(map[string]map[string]bool)
	for _, pkg := range lock.Package {
		if pkg.Source == "" {
			continue
		}
		if external[pkg.Name] == nil {
			external[pkg.Name] = make(map[string]bool)
		}
		external[pkg.Name][pkg.Version] = true
	}
	crates := make(map[string][]string)
	for name, versions := range lock.memberVersions() {
		for _, version := range slices.Sorted(maps.Keys(versions)) {
			if version == "" && len(external[name]) == 0 || version != "" && !external[name][version] {
				continue
			}
			label := "@" + hub + "//" + name
			if len(versions) > 1 {
				label += "-" + version
			}
			crate := crateNameEscaper.Replace(name)
			crates[crate] = append(crates[crate], label)
		}
	}
	return crates
}

// offers reports whether the hub of the lock has the target: name-version for every locked crate, or the plain name of
// a crate that the members use in one version.
func (lock *cargoLock) offers(target string) bool {
	name := cratePackage(target)
	return slices.Contains(lock.memberCrates("")[crateNameEscaper.Replace(name)], "@//"+target) ||
		slices.ContainsFunc(lock.Package, func(pkg cargoLockPackage) bool {
			return pkg.Source != "" && pkg.Name == name && target == name+"-"+pkg.Version
		})
}

// plainVersion returns "-" and the version behind the plain name of a crate, or "" when the lock does not tell.
func (lock *cargoLock) plainVersion(name string) string {
	if lock == nil {
		return ""
	}
	members := slices.Collect(maps.Keys(lock.memberVersions()[name]))
	if len(members) != 1 {
		return ""
	}
	for _, pkg := range lock.Package {
		if pkg.Source != "" && pkg.Name == name && (members[0] == "" || members[0] == pkg.Version) {
			return "-" + pkg.Version
		}
	}
	return ""
}
