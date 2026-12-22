package common

import (
	"encoding/json"
	"path"
	"path/filepath"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

var npmManifestFile = ManifestName("npm")

func OwningPackageJSON(c *config.Config, pkg string) string {
	dir, ok := NearestDir(c, pkg, npmManifestFile)
	if !ok {
		return ""
	}
	return path.Join(dir, npmManifestFile)
}

func NpmMissingHint(c *config.Config, pkg, name string) string {
	owner := OwningPackageJSON(c, pkg)
	if owner == "" {
		owner = npmManifestFile
	}
	return "add \"" + NpmPackageName(name) + "\" to " + owner + " dependencies"
}

type packageJSON struct {
	Type            string                     `json:"type"`
	Dependencies    map[string]json.RawMessage `json:"dependencies"`
	DevDependencies map[string]json.RawMessage `json:"devDependencies"`
	Workspaces      json.RawMessage            `json:"workspaces"`
	valid           bool
}

func readPackageJSON(c *config.Config, rel string) (packageJSON, bool) {
	pkg := Cached(c, "package.json", rel, func() (pkg packageJSON) {
		data, err := ReadSource(absPath(c, rel))
		pkg.valid = err == nil && json.Unmarshal(data, &pkg) == nil
		return pkg
	})
	return pkg, pkg.valid
}

func IsESMPackage(c *config.Config, pkg string) bool {
	owner := OwningPackageJSON(c, pkg)
	if owner == "" {
		return false
	}
	p, _ := readPackageJSON(c, owner)
	return p.Type == "module"
}

func RootDeclares(c *config.Config, names ...string) bool {
	p, ok := readPackageJSON(c, npmManifestFile)
	if !ok {
		return false
	}
	for _, name := range names {
		_, dep := p.Dependencies[name]
		_, dev := p.DevDependencies[name]
		if !dep && !dev {
			return false
		}
	}
	return true
}

var JestConfigs = []string{"jest.config.js", "jest.config.mjs", "jest.config.cjs", "jest.config.json"}

func JestConfig(c *config.Config, pkg string) string {
	for _, name := range JestConfigs {
		if IsFile(c, path.Join(pkg, name)) {
			return name
		}
	}
	return ""
}

const (
	RootNodeModules = "//:node_modules"
	RootPackageJSON = "//:package_json"
)

type JestSetup struct {
	esm    bool
	config string
}

func NewJestSetup(c *config.Config, pkg string) (*JestSetup, string) {
	if !RootDeclares(c, "jest-cli", "jest-junit") {
		return nil, `add "jest-cli" and "jest-junit" to devDependencies in ` + npmManifestFile
	}
	return &JestSetup{esm: IsESMPackage(c, pkg), config: JestConfig(c, pkg)}, ""
}

func (s *JestSetup) Apply(r *rule.Rule) {
	r.SetAttr("node_modules", RootNodeModules)
	r.SetAttr("package_json", RootPackageJSON)
	if s.esm {
		r.SetAttr("node_options", []string{"--experimental-vm-modules"})
	}
	if s.config != "" {
		r.SetAttr("config", s.config)
	}
}

func NearestTSConfig(c *config.Config, rel string) string {
	dir, ok := NearestDir(c, rel, "tsconfig.json")
	switch {
	case !ok:
		return ""
	case dir == rel:
		return ":tsconfig"
	}
	return "//" + dir + ":tsconfig"
}

func TSConfigParents(repoRoot, rel string) ([]string, error) {
	data, err := ReadSource(filepath.Join(repoRoot, filepath.FromSlash(rel), "tsconfig.json"))
	if err != nil {
		return nil, err
	}
	var raw struct {
		Extends json.RawMessage `json:"extends"`
	}
	if err := unmarshalJSONC(data, &raw); err != nil {
		return nil, err
	}
	var list []string
	var one string
	if json.Unmarshal(raw.Extends, &one) == nil {
		list = []string{one}
	} else {
		_ = json.Unmarshal(raw.Extends, &list)
	}
	var out []string
	for _, ext := range list {
		base, ok := pathExtendsBase(filepath.Join(repoRoot, filepath.FromSlash(rel)), ext)
		if !ok {
			continue
		}
		abs, ok := existingConfigFile(base)
		if !ok {
			continue
		}
		file, ok := workspaceRel(repoRoot, abs)
		if !ok {
			continue
		}
		dir, base := path.Dir(file), path.Base(file)
		if dir == "." {
			dir = ""
		}
		name := base
		if base == "tsconfig.json" {
			name = "tsconfig"
		}
		if dir == rel {
			out = append(out, ":"+name)
		} else {
			out = append(out, "//"+dir+":"+name)
		}
	}
	return out, nil
}
