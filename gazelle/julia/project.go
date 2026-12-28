package julia

import (
	"fmt"
	"maps"
	"regexp"
	"slices"
	"unicode"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/pelletier/go-toml/v2"
)

var uuidPattern = regexp.MustCompile(`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`)

type Project struct {
	Name     string
	UUID     string
	Deps     map[string]string
	Extras   map[string]string
	WeakDeps map[string]string
	Test     []string
}

type projectTOML struct {
	Name     string              `toml:"name"`
	UUID     string              `toml:"uuid"`
	Deps     map[string]any      `toml:"deps"`
	Extras   map[string]any      `toml:"extras"`
	WeakDeps map[string]any      `toml:"weakdeps"`
	Targets  map[string][]string `toml:"targets"`
}

func IsIdentifier(name string) bool {
	if name == "" {
		return false
	}
	for i, r := range name {
		switch {
		case r == '_' || unicode.IsLetter(r):
		case i > 0 && (unicode.IsDigit(r) || r == '!'):
		default:
			return false
		}
	}
	return true
}

func ParseProject(path string, content []byte) (Project, error) {
	var raw projectTOML
	if err := toml.Unmarshal(common.StripBOM(content), &raw); err != nil {
		return Project{}, fmt.Errorf("%s: invalid TOML: %v", path, err)
	}
	if raw.Name != "" && !IsIdentifier(raw.Name) {
		return Project{}, fmt.Errorf("%s: name %q is not a Julia identifier", path, raw.Name)
	}
	if !isASCII(raw.Name) {
		return Project{}, fmt.Errorf("%s: name %q must be ASCII to be a Bazel target name", path, raw.Name)
	}
	p := Project{Name: raw.Name, UUID: raw.UUID}
	var err error
	if p.Deps, err = uuidTable(path, "deps", raw.Deps); err != nil {
		return Project{}, err
	}
	if p.Extras, err = uuidTable(path, "extras", raw.Extras); err != nil {
		return Project{}, err
	}
	if p.WeakDeps, err = uuidTable(path, "weakdeps", raw.WeakDeps); err != nil {
		return Project{}, err
	}
	p.Test = raw.Targets["test"]
	for _, name := range p.Test {
		if _, ok := p.testUUID(name); !ok {
			return Project{}, fmt.Errorf("%s: [targets].test names %q, which is not in [extras], [weakdeps] or [deps]", path, name)
		}
	}
	return p, nil
}

func (p Project) testUUID(name string) (string, bool) {
	for _, table := range []map[string]string{p.Extras, p.WeakDeps, p.Deps} {
		if id, ok := table[name]; ok {
			return id, true
		}
	}
	return "", false
}

func isASCII(s string) bool {
	for _, r := range s {
		if r > unicode.MaxASCII {
			return false
		}
	}
	return true
}

func uuidTable(path, table string, raw map[string]any) (map[string]string, error) {
	names := slices.Sorted(maps.Keys(raw))
	out := make(map[string]string, len(raw))
	for _, name := range names {
		id, ok := raw[name].(string)
		if !ok || !uuidPattern.MatchString(id) {
			return nil, fmt.Errorf("%s: [%s] %s must be a UUID string", path, table, name)
		}
		out[name] = id
	}
	return out, nil
}

func (p Project) TestDeps(override *Project) map[string]string {
	out := make(map[string]string)
	if override != nil {
		maps.Copy(out, override.Deps)
	} else {
		for _, name := range p.Test {
			out[name], _ = p.testUUID(name)
		}
	}
	delete(out, p.Name)
	return out
}
