package common

import (
	"encoding/json"
	"path"
	"path/filepath"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

var npmManifestFile = ManifestName("npm")

func OwningPackageJSON(repoRoot, pkg string) string {
	for dir := pkg; ; dir = path.Dir(dir) {
		if dir == "." {
			dir = ""
		}
		if HasFile(repoRoot, path.Join(dir, npmManifestFile)) {
			return path.Join(dir, npmManifestFile)
		}
		if dir == "" {
			return ""
		}
	}
}

func NpmMissingHint(repoRoot, pkg, name string) string {
	owner := OwningPackageJSON(repoRoot, pkg)
	if owner == "" {
		owner = npmManifestFile
	}
	return "add \"" + NpmPackageName(name) + "\" to " + owner + " dependencies"
}

type packageJSON struct {
	Type            string                     `json:"type"`
	Dependencies    map[string]json.RawMessage `json:"dependencies"`
	DevDependencies map[string]json.RawMessage `json:"devDependencies"`
}

func readPackageJSON(repoRoot, rel string) (packageJSON, bool) {
	var pkg packageJSON
	data, err := ReadSource(filepath.Join(repoRoot, filepath.FromSlash(rel)))
	if err != nil || json.Unmarshal(data, &pkg) != nil {
		return pkg, false
	}
	return pkg, true
}

func IsESMPackage(repoRoot, pkg string) bool {
	owner := OwningPackageJSON(repoRoot, pkg)
	if owner == "" {
		return false
	}
	p, _ := readPackageJSON(repoRoot, owner)
	return p.Type == "module"
}

func RootDeclares(repoRoot string, names ...string) bool {
	p, ok := readPackageJSON(repoRoot, npmManifestFile)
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

func JestConfig(repoRoot, pkg string) string {
	for _, name := range JestConfigs {
		if HasFile(repoRoot, path.Join(pkg, name)) {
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

func NewJestSetup(repoRoot, pkg string) (*JestSetup, string) {
	if !RootDeclares(repoRoot, "jest-cli", "jest-junit") {
		return nil, `add "jest-cli" and "jest-junit" to devDependencies in ` + npmManifestFile
	}
	return &JestSetup{esm: IsESMPackage(repoRoot, pkg), config: JestConfig(repoRoot, pkg)}, ""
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

func NearestTSConfig(repoRoot, rel string) string {
	for dir := rel; ; dir = path.Dir(dir) {
		if dir == "." {
			dir = ""
		}
		if HasFile(repoRoot, path.Join(dir, "tsconfig.json")) {
			if dir == rel {
				return ":tsconfig"
			}
			return "//" + dir + ":tsconfig"
		}
		if dir == "" {
			return ""
		}
	}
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
