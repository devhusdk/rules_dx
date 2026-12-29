package common

import (
	"cmp"
	"fmt"
	"maps"
	"path"
	"regexp"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/pelletier/go-toml/v2"
)

type pyproject struct {
	Project struct {
		Name         string   `toml:"name"`
		Dependencies []string `toml:"dependencies"`
	} `toml:"project"`
	Groups *map[string][]any `toml:"dependency-groups"`
	Tool   struct {
		DX struct {
			Folders map[string][]string `toml:"dep-group-folders"`
		} `toml:"dx"`
	} `toml:"tool"`
}

var pythonSpec = regexp.MustCompile(`^\s*([A-Za-z0-9][-A-Za-z0-9._]*)\s*(?:\[([^\]]*)\])?`)

func parseRequirement(spec string) []pythonRequirement {
	match := pythonSpec.FindStringSubmatch(spec)
	if match == nil {
		return nil
	}
	extras := strings.FieldsFunc(match[2], func(r rune) bool { return r == ',' || r == ' ' })
	return requirementsOf(match[1], extras)
}

func (p pyproject) groupRequirements(name string, open []string) []pythonRequirement {
	if slices.Contains(open, name) {
		return nil
	}
	open = append(open, name)
	var needs []pythonRequirement
	for group, items := range *p.Groups {
		if pythonNormalize(group) != name {
			continue
		}
		for _, item := range items {
			switch item := item.(type) {
			case string:
				needs = append(needs, parseRequirement(item)...)
			case map[string]any:
				if included, ok := item["include-group"].(string); ok {
					needs = append(needs, p.groupRequirements(pythonNormalize(included), open)...)
				}
			}
		}
	}
	return needs
}

func (p pyproject) depGroups(lock *pythonManifest, withProject bool) map[string]map[string]bool {
	groups := map[string]map[string]bool{}
	members := lock.members
	if len(members) == 0 {
		members = []string{p.Project.Name}
	}
	if p.Groups == nil {
		if p.Project.Name == "" {
			return groups
		}
		needs := lock.memberRequirements(members)
		for _, member := range members {
			needs = append(needs, requirementsOf(member, nil)...)
		}
		groups[p.Project.Name] = lock.reached(needs)
		return groups
	}
	var shared []pythonRequirement
	if withProject && p.Project.Name != "" {
		shared = lock.memberRequirements(members)
		for _, spec := range p.Project.Dependencies {
			shared = append(shared, parseRequirement(spec)...)
		}
	}
	for name := range *p.Groups {
		groups[name] = lock.reached(append(slices.Clone(shared), p.groupRequirements(pythonNormalize(name), nil)...))
	}
	return groups
}

type pythonProject struct {
	hub    string
	groups map[string]map[string]bool
	// Why: when the versions of two groups exclude each other, only the folder of a target tells which versions it was written for.
	folders map[string]string
	empty   bool
	known   bool
	err     error
}

func (p pythonProject) provides(group string, packages []string) bool {
	have, ok := p.groups[group]
	return ok && !slices.ContainsFunc(packages, func(name string) bool { return !have[name] })
}

func (p pythonProject) largestFirst() []string {
	return slices.SortedFunc(maps.Keys(p.groups), func(a, b string) int {
		return cmp.Or(cmp.Compare(len(p.groups[b]), len(p.groups[a])), cmp.Compare(a, b))
	})
}

func (p pythonProject) folderGroup(rel string) (string, bool) {
	for dir := path.Clean(rel); ; dir = path.Dir(dir) {
		if own, ok := p.folders[dir]; ok || dir == "." {
			return own, ok
		}
	}
}

func (p pythonProject) preferred(rel string) []string {
	groups := p.largestFirst()
	if own, ok := p.folderGroup(rel); ok {
		return append([]string{own}, groups...)
	}
	return groups
}

func readPythonProject(c *config.Config, src externalSource) pythonProject {
	project := pythonProject{hub: src.apparentRepo()}
	file := path.Join(packageDir(src.Path), registryEntry("uv").Manifest)
	withProject := true
	if src.Tag != nil {
		withProject = !src.Tag.isFalse("include_project_dependencies")
		written, state := src.Tag.String("pyproject")
		if state == TagStringComputed {
			return project
		}
		if state == TagStringRead {
			local := false
			if file, local = src.Tag.LocalFile(written); !local {
				return project
			}
		}
	}
	lock := MustAs[*pythonManifest](src.Manifest)
	project.empty = len(lock.names) == 0
	content, err := ReadOptional(absPath(c, file))
	if err != nil {
		project.err = fmt.Errorf("cannot read %s: %w", file, pathCause(err))
		return project
	}
	if content == nil {
		return project
	}
	var manifest pyproject
	if err = toml.Unmarshal(content, &manifest); err != nil {
		project.err = fmt.Errorf("cannot read %s: %w", file, err)
		return project
	}
	project.groups, project.known = manifest.depGroups(lock, withProject), true
	project.folders = map[string]string{}
	for group, folders := range manifest.Tool.DX.Folders {
		for _, folder := range folders {
			project.folders[path.Join(packageDir(file), folder)] = group
		}
	}
	return project
}

type pythonScope struct {
	nearest, all []pythonProject
}

func pythonScopeOf(c *config.Config) pythonScope {
	idx := inheritedExternal(c)
	if idx == nil {
		return pythonScope{}
	}
	nearest := idx.sources["python"]
	var tagged taggedSources
	if !idx.directed["python"] {
		tagged = readTaggedSources(c, "python")
	}
	if len(tagged.problems) > 0 || slices.ContainsFunc(nearest, func(src externalSource) bool { return src.Problem != "" || src.Unread != "" }) {
		return pythonScope{}
	}
	read := func(sources []externalSource) []pythonProject {
		projects := make([]pythonProject, 0, len(sources))
		for _, src := range sources {
			projects = append(projects, Cached(c, "python project", src.Repo+"\n"+src.Path, func() pythonProject { return readPythonProject(c, src) }))
		}
		return projects
	}
	others := slices.DeleteFunc(slices.Clone(tagged.sources), func(src externalSource) bool {
		return slices.ContainsFunc(nearest, func(have externalSource) bool { return have.Repo == src.Repo && have.Path == src.Path })
	})
	scope := pythonScope{nearest: read(nearest)}
	scope.all = append(slices.Clone(scope.nearest), read(others)...)
	return scope
}

func (s pythonScope) fits(group string, needs map[string][]string) bool {
	for hub, packages := range needs {
		if !slices.ContainsFunc(s.all, func(p pythonProject) bool { return p.hub == hub && p.provides(group, packages) }) {
			return false
		}
	}
	return true
}

func (s pythonScope) defines(group string) bool {
	return slices.ContainsFunc(s.all, func(p pythonProject) bool { _, ok := p.groups[group]; return ok })
}

func PythonGroupsKeepTogether(c *config.Config, hub, pkg, with string) bool {
	found := false
	for _, p := range pythonScopeOf(c).all {
		if p.hub != hub {
			continue
		}
		if !p.known {
			return false
		}
		for _, have := range p.groups {
			if !have[pythonNormalize(pkg)] {
				continue
			}
			if !have[pythonNormalize(with)] {
				return false
			}
			found = true
		}
	}
	return found
}

func HasPythonProjects(c *config.Config) bool { return len(pythonScopeOf(c).all) > 0 }

func GonePythonDepGroup(c *config.Config, group string) bool {
	scope := pythonScopeOf(c)
	return len(scope.all) > 0 && !slices.ContainsFunc(scope.all, func(p pythonProject) bool { return !p.known }) && !scope.defines(group)
}

func PythonDepGroup(c *config.Config, rel, written string, deps []label.Label) (group, problem string) {
	scope := pythonScopeOf(c)
	needs := map[string][]string{}
	var listed []string
	for _, dep := range deps {
		if slices.ContainsFunc(scope.all, func(p pythonProject) bool { return p.hub == dep.Repo }) {
			needs[dep.Repo] = append(needs[dep.Repo], pythonNormalize(dep.Pkg))
			listed = append(listed, dep.String())
		}
	}
	if len(needs) == 0 {
		own := scope.nearest
		if len(own) == 0 && len(scope.all) == 1 {
			own = scope.all
		}
		if len(own) == 0 || own[0].empty || written != "" {
			return "", ""
		}
		needs[own[0].hub] = nil
	}
	var candidates []pythonProject
	for _, p := range scope.all {
		if _, needed := needs[p.hub]; !needed {
			continue
		}
		if p.err != nil && len(listed) > 0 {
			return "", p.err.Error()
		}
		if !p.known {
			return "", ""
		}
		candidates = append(candidates, p)
	}
	if written != "" {
		if scope.defines(written) && !scope.fits(written, needs) {
			return "", fmt.Sprintf("its dep_group %q does not have all of %s", written, strings.Join(listed, ", "))
		}
		return "", ""
	}
	for _, p := range candidates {
		for _, group := range p.preferred(rel) {
			if scope.fits(group, needs) {
				return group, ""
			}
		}
	}
	if len(listed) == 0 {
		return "", ""
	}
	return "", "no dependency group has all of " + strings.Join(listed, ", ")
}

func PythonGroupPackages(c *config.Config, hub, group, prefix string) []string {
	var found []string
	for _, p := range pythonScopeOf(c).all {
		if p.hub != hub {
			continue
		}
		for name := range p.groups[group] {
			if strings.HasPrefix(name, prefix) && !slices.Contains(found, name) {
				found = append(found, name)
			}
		}
	}
	slices.Sort(found)
	return found
}

// Why: the checks of a library without a dep_group take each package from a group that has it, so only a group named for the folder is better.
func PythonLibraryDepGroup(c *config.Config, rel, written string, deps []label.Label) (group, problem string) {
	if len(deps) == 0 {
		return "", ""
	}
	group, problem = PythonDepGroup(c, rel, written, deps)
	if written != "" {
		return "", problem
	}
	named := func(p pythonProject) bool { own, ok := p.folderGroup(rel); return ok && own == group }
	if !slices.ContainsFunc(pythonScopeOf(c).all, named) {
		return "", ""
	}
	return group, ""
}

func NoticeLibraryDepGroup(c *config.Config, r *rule.Rule, from label.Label, problem string) {
	buildFile := BuildFilePath(c, from.Pkg)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf("dx check skips %s %q in %s: %s", r.Kind(), r.Name(), buildFile, problem)})
}

func NoticeDepGroup(c *config.Config, r *rule.Rule, from label.Label, problem string) {
	buildFile := BuildFilePath(c, from.Pkg)
	depNotices.add(BuildNotice{Path: buildFile, Message: fmt.Sprintf("%s %q in %s does not build, and Bazel skips it in a pattern such as //...: %s", r.Kind(), r.Name(), buildFile, problem)})
}
