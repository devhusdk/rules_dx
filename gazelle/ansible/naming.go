package ansible

import (
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
	"go.yaml.in/yaml/v3"
)

const (
	LibraryKind   = "ansible_library"
	targetName    = "ansible"
	galaxyFile    = "galaxy.yml"
	runtimeSource = "meta/runtime.yml"
	rolesPrefix   = "roles/"
	pathPrefix    = "//"
	templatesDir  = "templates"
	sniffBytes    = 4096
)

var (
	collectionName = regexp.MustCompile(`^[a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*$`)
	pluginName     = regexp.MustCompile(`^([a-z_][a-z0-9_]*\.[a-z_][a-z0-9_]*)(?:\.[A-Za-z_]\w*)+$`)
	shortName      = regexp.MustCompile(`^[a-z_][a-z0-9_]*$`)
	playbookKey    = regexp.MustCompile(`(?m)^(?:- +hosts:|  hosts:|(?:- +|  )(?:ansible\.(?:builtin|legacy)\.)?import_playbook:)`)
	listStart      = regexp.MustCompile(`\A(?:[ \t]*(?:#[^\n]*|%[^\n]*|---[^\n]*)?\r?\n)*- `)
)

var roleDirs = []string{"tasks", "meta", "handlers", "defaults", "vars"}

func isYAML(name string) bool { return common.HasExt(name, []string{".yaml", ".yml"}) }

func isPlaybook(head []byte) bool { return listStart.Match(head) && playbookKey.Match(head) }

func isVaulted(content []byte) bool { return strings.HasPrefix(string(content), "$ANSIBLE_VAULT;") }

func collectionOf(plugin string) string {
	if m := pluginName.FindStringSubmatch(plugin); m != nil {
		return m[1]
	}
	return ""
}

func isBuiltinCollection(name string) bool {
	return name == "ansible.builtin" || name == "ansible.legacy"
}

func withoutBuiltin(name string) string {
	for _, prefix := range []string{"ansible.builtin.", "ansible.legacy."} {
		if short, ok := strings.CutPrefix(name, prefix); ok {
			return short
		}
	}
	return name
}

func isTemplated(value string) bool { return strings.Contains(value, "{{") }

func repoPath(c *config.Config, rel string) string {
	return filepath.Join(c.RepoRoot, filepath.FromSlash(rel))
}

func roleMain(c *config.Config, role, dir string) string {
	for _, name := range []string{"main.yml", "main.yaml"} {
		if file := path.Join(role, dir, name); common.IsFile(c, file) {
			return file
		}
	}
	return ""
}

func isRole(c *config.Config, dir string) bool {
	return slices.ContainsFunc(roleDirs, func(sub string) bool {
		return (sub == "tasks" || sub == "meta" || path.Base(path.Dir(dir)) == "roles") && roleMain(c, dir, sub) != ""
	})
}

func primaryMain(c *config.Config, role string) string {
	for _, sub := range roleDirs {
		if file := roleMain(c, role, sub); file != "" {
			return file
		}
	}
	return ""
}

func roleOf(c *config.Config, file string) (role, sub string, ok bool) {
	for dir := range common.Parents(file) {
		if slices.Contains(roleDirs, path.Base(dir)) {
			if parent := strings.TrimPrefix(path.Dir(dir), "."); isRole(c, parent) {
				return parent, path.Base(dir), true
			}
		}
	}
	return "", "", false
}

type localCollection struct {
	dir, name string
	err       error
}

func collectionAt(c *config.Config, rel string) localCollection {
	dir, ok := common.NearestDir(c, rel, galaxyFile)
	if !ok {
		return localCollection{}
	}
	return common.Cached(c, "ansible collection", dir, func() localCollection {
		var galaxy struct{ Namespace, Name string }
		content, err := common.ReadSource(repoPath(c, path.Join(dir, galaxyFile)))
		if err == nil {
			err = yaml.Unmarshal(content, &galaxy)
		}
		if err != nil {
			return localCollection{dir: dir, err: err}
		}
		name := galaxy.Namespace + "." + galaxy.Name
		if !collectionName.MatchString(name) {
			return localCollection{}
		}
		return localCollection{dir: dir, name: name}
	})
}

func (l localCollection) hasModule(c *config.Config, name string) bool {
	return l.name != "" && slices.ContainsFunc([]string{"plugins/modules/", "plugins/action/"}, func(dir string) bool {
		return hasPlugin(c, path.Join(l.dir, dir), name)
	})
}

func hasPlugin(c *config.Config, dir, name string) bool {
	return slices.ContainsFunc([]string{"", ".py", ".ps1", ".sh"}, func(ext string) bool {
		return common.IsFile(c, path.Join(dir, name+ext))
	})
}

type roleList struct {
	file  string
	names []string
	err   error
}

func requiredRoles(c *config.Config, rel string) []roleList {
	var out []roleList
	for dir := range common.Ancestors(rel) {
		for _, name := range []string{"requirements.yml", "requirements.yaml", "roles/requirements.yml", "roles/requirements.yaml"} {
			if file := path.Join(dir, name); common.IsFile(c, file) {
				out = append(out, listedRoles(c, file))
			}
		}
	}
	return out
}

func listedRoles(c *config.Config, file string) roleList {
	return common.Cached(c, "ansible required roles", file, func() roleList {
		list := roleList{file: file}
		var docs []*yaml.Node
		content, err := common.ReadSource(repoPath(c, file))
		if err == nil {
			docs, err = parseDocuments(content)
		}
		if err != nil {
			list.err = err
			return list
		}
		for _, doc := range docs {
			roles := itemsOf(doc)
			if roles == nil {
				roles = itemsOf(valueOf(doc, "roles"))
			}
			for _, role := range roles {
				params := paramsOf(role)
				name := firstOf(params, "name", "role", "src", plainParam)
				list.names = append(list.names, strings.TrimSuffix(strings.TrimSuffix(path.Base(name), ".git"), ".tar.gz"))
			}
		}
		return list
	})
}
