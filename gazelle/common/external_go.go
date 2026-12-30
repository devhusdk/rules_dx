package common

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"golang.org/x/mod/modfile"
)

var goModFile = ManifestName("go")

var goDefaultLibraryModules = []string{"cel.dev/cel-go", "github.com/authzed/cel-go", "github.com/google/cel-go", "github.com/google/go-jsonnet"}

const goDefaultLibrary = "go_default_library"

const goWorkFile = "go.work"

type goModManifest struct {
	direct   []string
	indirect []string
	local    []string
}

func parseGoModManifest(content []byte, file string) (externalManifest, error) {
	mf, err := modfile.Parse(file, content, nil)
	if err != nil {
		return nil, err
	}
	m := &goModManifest{}
	if mf.Module != nil {
		m.local = append(m.local, mf.Module.Mod.Path)
	}
	replaced := replacedByFolder(mf.Replace)
	for _, r := range mf.Require {
		switch {
		case slices.Contains(replaced, r.Mod.Path):
			m.local = append(m.local, r.Mod.Path)
		case r.Indirect:
			m.indirect = append(m.indirect, r.Mod.Path)
		default:
			m.direct = append(m.direct, r.Mod.Path)
		}
	}
	return m, nil
}

func replacedByFolder(replaces []*modfile.Replace) []string {
	var local []string
	for _, r := range replaces {
		if r.New.Version == "" && modfile.IsDirectoryPath(r.New.Path) {
			local = append(local, r.Old.Path)
		}
	}
	return local
}

func readGoWork(repoRoot, file string) (*modfile.WorkFile, error) {
	content, err := ReadSource(filepath.Join(repoRoot, filepath.FromSlash(file)))
	if err != nil {
		return nil, err
	}
	return modfile.ParseWork(file, content, nil)
}

func goWorkMembers(repoRoot, file string) ([]string, error) {
	work, err := readGoWork(repoRoot, file)
	if err != nil {
		return nil, err
	}
	var members []string
	for _, use := range work.Use {
		if !path.IsAbs(use.Path) {
			members = append(members, path.Join(path.Dir(file), use.Path, goModFile))
		}
	}
	return members, nil
}

func goWorkModules(c *config.Config, dir string) ([]string, error) {
	workDir, ok := NearestDir(c, dir, goWorkFile)
	if !ok {
		return nil, nil
	}
	type goWork struct {
		modules []string
		err     error
	}
	work := Cached(c, goWorkFile, workDir, func() goWork {
		file := path.Join(workDir, goWorkFile)
		parsed, err := readGoWork(c.RepoRoot, file)
		if err != nil {
			return goWork{err: &ManifestError{Path: file, Err: err}}
		}
		var modules, required []string
		replaced := replacedByFolder(parsed.Replace)
		for _, use := range parsed.Use {
			root := filepath.FromSlash(use.Path)
			if !filepath.IsAbs(root) {
				root = filepath.Join(absPath(c, workDir), root)
			}
			var used []byte
			used, err = ReadSource(filepath.Join(root, goModFile))
			if err != nil {
				return goWork{err: &ManifestError{Path: file, Err: err}}
			}
			var mod *modfile.File
			mod, err = modfile.Parse(goModFile, used, nil)
			if err != nil {
				return goWork{err: &ManifestError{Path: file, Err: err}}
			}
			if mod.Module != nil {
				modules = append(modules, mod.Module.Mod.Path)
			}
			for _, r := range mod.Require {
				required = append(required, r.Mod.Path)
			}
			replaced = append(replaced, replacedByFolder(mod.Replace)...)
		}
		for _, name := range replaced {
			if slices.Contains(required, name) {
				modules = append(modules, name)
			}
		}
		return goWork{modules: modules}
	})
	return work.modules, work.err
}

func NearestGoModule(c *config.Config, pkg, imp string) ([]label.Label, error) {
	dir, ok := NearestDir(c, pkg, goModFile)
	if !ok {
		return nil, nil
	}
	if _, problem := sourcesFor(c, "go"); problem != "" {
		return nil, nil
	}
	idx := inheritedExternal(c)
	if idx == nil {
		return nil, nil
	}
	for _, src := range idx.sources["go"] {
		if src.Path != path.Join(dir, goModFile) {
			continue
		}
		labels, _ := src.lookup(imp)
		if len(labels) == 0 {
			return nil, nil
		}
		used, err := goWorkModules(c, dir)
		if err != nil {
			return nil, err
		}
		if len(longestModule(used, imp)) >= len(longestModule(MustAs[*goModManifest](src.Manifest).direct, imp)) {
			return nil, nil
		}
		return labels, nil
	}
	return nil, nil
}

func longestModule(mods []string, imp string) string {
	best := ""
	for _, mod := range mods {
		if (imp == mod || strings.HasPrefix(imp, mod+"/")) && len(mod) > len(best) {
			best = mod
		}
	}
	return best
}

func (m *goModManifest) Lookup(_, imp string) ([]label.Label, string) {
	mod := longestModule(slices.Concat(m.direct, m.indirect, m.local), imp)
	switch {
	case mod == "" || slices.Contains(m.local, mod):
		return nil, ""
	case !slices.Contains(m.direct, mod):
		return nil, "module " + mod + " is only an indirect require; require it directly and run go mod tidy"
	}
	pkg := strings.TrimPrefix(strings.TrimPrefix(imp, mod), "/")
	return []label.Label{label.New(label.ImportPathToBazelRepoName(mod), pkg, goLibName(imp))}, ""
}

func WrittenGoPackage(c *config.Config, r *rule.Rule, attr string, from label.Label, imp string, found []label.Label) []label.Label {
	repos := importedRepos(c)
	written := slices.DeleteFunc(dependedLabels(r, attr, from), func(dep label.Label) bool {
		if dep.Repo == "" || dep.Repo == from.Repo || dep.Name != goDepName(c, dep.Repo, imp) {
			return true
		}
		if repo, imported := repos[dep.Repo]; imported {
			return !isGoPackage(repo, dep.Pkg, imp)
		}
		return len(found) > 0
	})
	if len(written) == 0 || slices.ContainsFunc(found, func(dep label.Label) bool { return slices.Contains(written, dep) }) {
		return found
	}
	slices.SortFunc(written, func(a, b label.Label) int { return strings.Compare(a.String(), b.String()) })
	return closestToPath(slices.Compact(written), imp)
}

// Why: a module that is a Bazel dependency can hold two packages of one name, such as rule and v2/rule, and the import path ends in the folder of the right one.
func closestToPath(packages []label.Label, imp string) []label.Label {
	longest := -1
	var closest []label.Label
	for _, l := range packages {
		if l.Pkg != "" && l.Pkg != imp && !strings.HasSuffix(imp, "/"+l.Pkg) {
			continue
		}
		if len(l.Pkg) > longest {
			longest, closest = len(l.Pkg), nil
		}
		if len(l.Pkg) == longest {
			closest = append(closest, l)
		}
	}
	if len(closest) == 0 {
		return packages
	}
	return closest
}

func NameGoDeps(c *config.Config, imp string, labels []label.Label) []label.Label {
	named := slices.Clone(labels)
	for i, l := range named {
		if l.Name == goLibName(imp) {
			named[i].Name = goDepName(c, l.Repo, imp)
		}
	}
	return named
}

func goDepName(c *config.Config, repo, imp string) string {
	if goDefaultLibraryRepos(c)[repo] {
		return goDefaultLibrary
	}
	return goLibName(imp)
}

func goDefaultLibraryRepos(c *config.Config) map[string]bool {
	return Cached(c, goDefaultLibrary, "", func() map[string]bool {
		repos := make(map[string]bool)
		for _, module := range goDefaultLibraryModules {
			repos[label.ImportPathToBazelRepoName(module)] = true
		}
		for _, tag := range ModuleTags(c.RepoRoot) {
			if tag.Class != "gazelle_override" {
				continue
			}
			if module, read := tag.String("path"); read == TagStringRead {
				repos[label.ImportPathToBazelRepoName(module)] = slices.Contains(tag.Strings("directives"), "gazelle:go_naming_convention "+goDefaultLibrary)
			}
		}
		return repos
	})
}

func importedRepos(c *config.Config) map[string]string {
	return Cached(c, "imported repos", "", func() map[string]string {
		repos := make(map[string]string)
		for _, tag := range ModuleTags(c.RepoRoot) {
			for repo, apparent := range tag.imports.names {
				repos[apparent] = repo
			}
		}
		return repos
	})
}

func ImportedRepo(c *config.Config, repo string) bool {
	_, imported := importedRepos(c)[repo]
	return imported
}

func isGoPackage(repo, pkg, imp string) bool {
	mod := imp
	if pkg != "" {
		var inside bool
		if mod, inside = strings.CutSuffix(imp, "/"+pkg); !inside {
			return false
		}
	}
	return repo == label.ImportPathToBazelRepoName(mod)
}

func goLibName(imp string) string {
	name := path.Base(imp)
	if isMajorVersion(name) {
		if dir := path.Dir(imp); dir != "." {
			name = path.Base(dir)
		}
	}
	return strings.ReplaceAll(name, ".", "_")
}

func isMajorVersion(s string) bool {
	if len(s) < 2 || s[0] != 'v' {
		return false
	}
	for _, r := range s[1:] {
		if r < '0' || r > '9' {
			return false
		}
	}
	return true
}
