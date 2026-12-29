package common

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"maps"
	"math"
	"path"
	"slices"
	"strconv"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
	"go.yaml.in/yaml/v3"
)

func IsPnpmWorkspaceMember(c *config.Config, rel string) (bool, error) {
	if rel == "" || c == nil || c.RepoRoot == "" {
		return false, nil
	}
	if found, err := HasManifest(c, path.Join(rel, npmManifestFile)); !found {
		return false, err
	}
	for dir := range Parents(rel) {
		locked, err := HasManifest(c, path.Join(dir, npmLockFile))
		if err != nil {
			return false, err
		}
		if locked {
			sub := strings.TrimPrefix(strings.TrimPrefix(rel, dir), "/")
			workspace := Cached(c, "npm workspace", dir, func() npmWorkspace { return readNpmWorkspace(c, dir) })
			if workspace.err != nil {
				return false, workspace.err
			}
			if matchesWorkspace(workspace.patterns, sub) {
				return true, nil
			}
		}
	}
	return false, nil
}

func IsPnpmPackage(c *config.Config, rel string) (bool, error) {
	if member, err := IsPnpmWorkspaceMember(c, rel); member || err != nil {
		return member, err
	}
	return isPnpmLinked(c, rel)
}

func UninstalledNpmDependency(c *config.Config, rel string) (string, string, error) {
	dir, ok := NearestDir(c, rel, npmManifestFile)
	if !ok || dir == "" {
		return "", "", nil
	}
	if locked, err := npmBelow(c, dir); locked || err != nil {
		return "", "", err
	}
	if linked, err := isPnpmLinked(c, dir); linked || err != nil {
		return "", "", err
	}
	var declared struct {
		Dependencies    map[string]string `json:"dependencies"`
		DevDependencies map[string]string `json:"devDependencies"`
	}
	manifest := path.Join(dir, npmManifestFile)
	if err := ReadManifest(c.RepoRoot, manifest, func(content []byte) error {
		return json.Unmarshal(content, &declared)
	}); err != nil {
		return "", "", err
	}
	versions := maps.Clone(declared.DevDependencies)
	if versions == nil {
		versions = map[string]string{}
	}
	maps.Copy(versions, declared.Dependencies)
	for _, name := range slices.Sorted(maps.Keys(versions)) {
		if strings.HasPrefix(versions[name], "workspace:") {
			continue
		}
		if labels, _ := ExternalLabels(c, "npm", name); len(labels) == 0 {
			return name, manifest, nil
		}
	}
	return "", "", nil
}

func isPnpmLinked(c *config.Config, rel string) (bool, error) {
	if c == nil || c.RepoRoot == "" {
		return false, nil
	}
	if found, err := HasManifest(c, path.Join(rel, npmManifestFile)); !found {
		return false, err
	}
	for dir := rel; ; dir = parentDir(dir) {
		linked := Cached(c, "npm links", dir, func() npmLinks { return readNpmLinks(c, dir) })
		if linked.err != nil {
			return false, linked.err
		}
		if linked.dirs[rel] {
			return true, nil
		}
		if dir == "" {
			return false, nil
		}
	}
}

func parentDir(dir string) string {
	if parent := path.Dir(dir); parent != "." {
		return parent
	}
	return ""
}

const typeScriptPackage = "typescript"

func LockedTypeScript5(c *config.Config, rel string) (string, bool, error) {
	for dir := rel; ; dir = parentDir(dir) {
		file := path.Join(dir, npmLockFile)
		locked, err := HasManifest(c, file)
		if err != nil {
			return "", false, err
		}
		if locked {
			before6, readErr := locksTypeScriptBefore6(c, file, strings.TrimPrefix(strings.TrimPrefix(rel, dir), "/"))
			return file, before6, readErr
		}
		if dir == "" {
			return "", false, nil
		}
	}
}

func locksTypeScriptBefore6(c *config.Config, file, rel string) (bool, error) {
	majors := map[string][]int{}
	err := readPnpmLock(c, file, func(lock pnpmLockLinks) {
		for importer, sections := range lock.Importers {
			if importer == "." {
				importer = ""
			}
			for _, section := range []map[string]pnpmResolved{sections.Dependencies, sections.DevDependencies, sections.OptionalDependencies} {
				version, _, _ := strings.Cut(section[typeScriptPackage].Version, ".")
				if major, err := strconv.Atoi(version); err == nil {
					majors[importer] = append(majors[importer], major)
				}
			}
		}
	})
	if err != nil {
		return false, err
	}
	var found []int
	for dir := rel; ; dir = parentDir(dir) {
		if found = majors[dir]; len(found) > 0 || dir == "" {
			break
		}
	}
	if len(found) == 0 {
		for _, importer := range majors {
			found = append(found, importer...)
		}
	}
	return len(found) > 0 && slices.Max(found) < 6, nil
}

func readPnpmLock(c *config.Config, file string, visit func(pnpmLockLinks)) error {
	return ReadManifest(c.RepoRoot, file, func(content []byte) error {
		decoder := yaml.NewDecoder(bytes.NewReader(content))
		for {
			var lock pnpmLockLinks
			if err := decoder.Decode(&lock); errors.Is(err, io.EOF) {
				return nil
			} else if err != nil {
				return err
			}
			visit(lock)
		}
	})
}

type npmLinks struct {
	dirs map[string]bool
	err  error
}

type pnpmLockLinks struct {
	Importers map[string]struct {
		Dependencies         map[string]pnpmResolved `yaml:"dependencies"`
		DevDependencies      map[string]pnpmResolved `yaml:"devDependencies"`
		OptionalDependencies map[string]pnpmResolved `yaml:"optionalDependencies"`
	} `yaml:"importers"`
}

type pnpmResolved struct {
	Version string `yaml:"version"`
}

func readNpmLinks(c *config.Config, dir string) npmLinks {
	dirs := map[string]bool{}
	if locked, err := HasManifest(c, path.Join(dir, npmLockFile)); !locked {
		return npmLinks{dirs, err}
	}
	err := readPnpmLock(c, path.Join(dir, npmLockFile), func(lock pnpmLockLinks) {
		for importer, sections := range lock.Importers {
			for _, section := range []map[string]pnpmResolved{sections.Dependencies, sections.DevDependencies, sections.OptionalDependencies} {
				for _, resolved := range section {
					version, _, _ := strings.Cut(resolved.Version, "(")
					if target, ok := strings.CutPrefix(version, "link:"); ok {
						dirs[path.Join(dir, importer, target)] = true
					} else if local, found := strings.CutPrefix(version, "file:"); found {
						dirs[path.Join(dir, local)] = true
					}
				}
			}
		}
	})
	if dirs["."] {
		dirs[""] = true
	}
	return npmLinks{dirs, err}
}

func DropPackageWithoutManifest(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult, kind, name string) language.GenerateResult {
	existing := ExistingRule(args.File, kind, name)
	if existing == nil || HasComputedSources(existing) || slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == kind && r.Name() == name }) {
		return result
	}
	srcs := existing.AttrStrings("srcs")
	entries := NewEntries(args, kinds)
	if entries.Unedited(existing) && slices.ContainsFunc(srcs, isNpmManifestSource) && !slices.ContainsFunc(srcs, func(src string) bool {
		return !entries.Gone(src) && (entries.classify(src) != LabelEntry || entries.generated(src))
	}) {
		result.Empty = append(result.Empty, rule.NewRule(kind, name))
		if ExistingRule(args.File, NpmManifestKind, compiledManifestName) != nil {
			result.Empty = append(result.Empty, rule.NewRule(NpmManifestKind, compiledManifestName))
		}
		return result
	}
	if entries.Gone(npmManifestFile) {
		reason := path.Join(args.Rel, npmManifestFile) + " does not exist"
		if slices.ContainsFunc(srcs, isNpmManifestSource) {
			NoticeBroken(args.File, existing, reason)
		}
		if manifest := ExistingRule(args.File, NpmManifestKind, compiledManifestName); manifest != nil && manifest.AttrString("src") == npmManifestFile {
			NoticeBroken(args.File, manifest, reason)
		}
	}
	return result
}

func isNpmManifestSource(src string) bool {
	return src == npmManifestFile || src == ":"+compiledManifestName
}

type npmWorkspace struct {
	patterns []string
	err      error
}

func readNpmWorkspace(c *config.Config, dir string) npmWorkspace {
	var patterns []string
	err := ReadManifest(c.RepoRoot, path.Join(dir, "pnpm-workspace.yaml"), func(content []byte) error {
		var declared struct {
			Packages []string `yaml:"packages"`
		}
		err := yaml.Unmarshal(content, &declared)
		patterns = declared.Packages
		return err
	})
	if err != nil {
		return npmWorkspace{err: err}
	}
	pkg, err := readPackageJSON(c, path.Join(dir, npmManifestFile))
	return npmWorkspace{append(patterns, pkg.Workspaces...), err}
}

func workspacePattern(p string) (pattern string, negate bool) {
	p, negate = strings.CutPrefix(p, "!")
	return strings.TrimPrefix(strings.Trim(p, "/"), "./"), negate
}

func workspaceDepth(patterns []string) int {
	depth := 0
	for _, p := range patterns {
		pattern, negate := workspacePattern(p)
		switch {
		case negate || pattern == "." || pattern == "":
		case strings.Contains(pattern, "**"):
			return math.MaxInt
		default:
			for _, expanded := range globSegments(pattern) {
				depth = max(depth, len(expanded))
			}
		}
	}
	return depth
}

func matchesWorkspace(patterns []string, rel string) bool {
	matched := false
	for _, p := range patterns {
		pattern, negate := workspacePattern(p)
		if MatchGlob(pattern, rel) {
			matched = !negate
		}
	}
	return matched
}
