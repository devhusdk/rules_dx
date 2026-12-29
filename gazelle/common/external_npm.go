package common

import (
	"encoding/json"
	"path"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

var npmLockFile = LockName("npm")

type npmManifest struct {
	packages map[string]bool
	tools    map[string]bool
	dir      string
}

func npmBelow(c *config.Config, rel string) (bool, error) {
	if locked, err := HasManifest(c, path.Join(rel, npmLockFile)); locked || err != nil {
		return locked, err
	}
	return IsPnpmWorkspaceMember(c, rel)
}

func placeNpmManifest(m externalManifest, rel string) externalManifest {
	placed := *MustAs[*npmManifest](m)
	placed.dir = rel
	return &placed
}

func parseNpmManifest(content []byte, _ string) (externalManifest, error) {
	var pkg struct {
		Dependencies         map[string]json.RawMessage `json:"dependencies"`
		DevDependencies      map[string]json.RawMessage `json:"devDependencies"`
		OptionalDependencies map[string]json.RawMessage `json:"optionalDependencies"`
		PeerDependencies     map[string]json.RawMessage `json:"peerDependencies"`
	}
	if err := json.Unmarshal(content, &pkg); err != nil {
		return nil, err
	}
	m := &npmManifest{packages: map[string]bool{}, tools: map[string]bool{}}
	for name := range pkg.DevDependencies {
		m.tools[name] = true
	}
	for _, deps := range []map[string]json.RawMessage{pkg.Dependencies, pkg.DevDependencies, pkg.OptionalDependencies, pkg.PeerDependencies} {
		for name := range deps {
			m.packages[name] = true
		}
	}
	return m, nil
}

var virtualModules = []struct{ prefix, pkg string }{
	{"astro:db", "@astrojs/db"},
	{"astro:", "astro"},
	{"$app/", "@sveltejs/kit"},
	{"$env/", "@sveltejs/kit"},
	{"$service-worker", "@sveltejs/kit"},
}

func NpmPackageName(spec string) string {
	for _, module := range virtualModules {
		if strings.HasPrefix(spec, module.prefix) {
			return module.pkg
		}
	}
	parts := strings.Split(spec, "/")
	if strings.HasPrefix(spec, "@") && len(parts) >= 2 {
		return parts[0] + "/" + parts[1]
	}
	return parts[0]
}

const (
	typesScope = "@types/"
	nodeTypes  = typesScope + "node"
)

func typesPackage(spec string) string {
	if IsNodeBuiltin(spec) {
		return nodeTypes
	}
	name := NpmPackageName(spec)
	if strings.HasPrefix(name, typesScope) {
		return name
	}
	return typesScope + strings.ReplaceAll(strings.TrimPrefix(name, "@"), "/", "__")
}

func (m *npmManifest) Lookup(_, name string) ([]label.Label, string) {
	pkg := NpmPackageName(name)
	if !m.packages[pkg] {
		return nil, ""
	}
	return []label.Label{{Pkg: m.dir, Name: "node_modules/" + pkg}}, ""
}
