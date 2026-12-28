package rust

import (
	"errors"
	"fmt"
	"maps"
	"regexp"
	"slices"
	"strconv"
	"strings"

	"github.com/pelletier/go-toml/v2"
)

type cargoTOML struct {
	Package           *cargoTOMLPackage            `toml:"package"`
	Lib               *cargoTOMLTarget             `toml:"lib"`
	Bin               []cargoTOMLTarget            `toml:"bin"`
	Test              []cargoTOMLTarget            `toml:"test"`
	Example           []cargoTOMLTarget            `toml:"example"`
	Bench             []cargoTOMLTarget            `toml:"bench"`
	Workspace         *cargoTOMLWorkspace          `toml:"workspace"`
	Features          map[string][]string          `toml:"features"`
	Dependencies      map[string]any               `toml:"dependencies"`
	DevDependencies   map[string]any               `toml:"dev-dependencies"`
	BuildDependencies map[string]any               `toml:"build-dependencies"`
	Target            map[string]cargoTOMLPlatform `toml:"target"`
}

type cargoTOMLPlatform struct {
	Dependencies      map[string]any `toml:"dependencies"`
	DevDependencies   map[string]any `toml:"dev-dependencies"`
	BuildDependencies map[string]any `toml:"build-dependencies"`
}

type cargoTOMLWorkspace struct {
	Package struct {
		Version     string `toml:"version"`
		Edition     string `toml:"edition"`
		Description string `toml:"description"`
	} `toml:"package"`
	Dependencies map[string]any `toml:"dependencies"`
	Members      []string       `toml:"members"`
	Exclude      []string       `toml:"exclude"`
}

type cargoTOMLPackage struct {
	Name         string `toml:"name"`
	Workspace    string `toml:"workspace"`
	Version      any    `toml:"version"`
	Edition      any    `toml:"edition"`
	Description  any    `toml:"description"`
	Build        any    `toml:"build"`
	Autolib      *bool  `toml:"autolib"`
	Autobins     *bool  `toml:"autobins"`
	Autotests    *bool  `toml:"autotests"`
	Autoexamples *bool  `toml:"autoexamples"`
}

type cargoTOMLTarget struct {
	Name             string    `toml:"name"`
	Path             *string   `toml:"path"`
	Harness          *bool     `toml:"harness"`
	Test             *bool     `toml:"test"`
	Bench            *bool     `toml:"bench"`
	ProcMacro        *bool     `toml:"proc-macro"`
	CrateType        *[]string `toml:"crate-type"`
	RequiredFeatures *[]string `toml:"required-features"`
}

type cargoDepEntry struct {
	key       string
	cfg       string
	keyPath   string
	version   string
	depPath   *string
	pkg       *string
	workspace *bool
	optional  bool
	features  []string
}

var cargoDepTables = []string{"dependencies", "dev-dependencies", "build-dependencies", "workspace"}

func decodeCargoTOML(manifestPath string, content []byte) (*cargoTOML, error) {
	var doc cargoTOML
	if err := toml.Unmarshal(content, &doc); err != nil {
		return nil, cargoTOMLError(manifestPath, err)
	}
	var raw map[string]any
	if err := toml.Unmarshal(content, &raw); err != nil {
		return nil, cargoTOMLError(manifestPath, err)
	}
	if key, spelling := underscoreKey(raw); key != "" {
		return nil, fmt.Errorf("rust: %s: %s: write %s", manifestPath, key, spelling)
	}
	return &doc, nil
}

func tomlTable(value any) map[string]any {
	if table, ok := value.(map[string]any); ok {
		return table
	}
	return nil
}

func tomlArray(value any) []any {
	if array, ok := value.([]any); ok {
		return array
	}
	return nil
}

func underscoreKey(raw map[string]any) (string, string) {
	dependencyTables := [][2]string{{"dev_dependencies", "dev-dependencies"}, {"build_dependencies", "build-dependencies"}}
	for _, t := range dependencyTables {
		if _, ok := raw[t[0]]; ok {
			return t[0], t[1]
		}
	}
	platforms := tomlTable(raw["target"])
	for _, name := range slices.Sorted(maps.Keys(platforms)) {
		platform := tomlTable(platforms[name])
		for _, t := range dependencyTables {
			if _, ok := platform[t[0]]; ok {
				return "target." + name + "." + t[0], t[1]
			}
		}
	}
	for _, table := range []string{"lib", "bin", "test", "example", "bench"} {
		targets := tomlArray(raw[table])
		if one := tomlTable(raw[table]); one != nil {
			targets = []any{one}
		}
		for _, value := range targets {
			target := tomlTable(value)
			for _, k := range [][2]string{{"proc_macro", "proc-macro"}, {"crate_type", "crate-type"}} {
				if _, ok := target[k[0]]; ok {
					return table + "." + k[0], k[1]
				}
			}
		}
	}
	return "", ""
}

func (doc *cargoTOML) declaredFeatures() map[string]bool {
	features := make(map[string]bool)
	explicit := make(map[string]bool)
	for name, enables := range doc.Features {
		features[name] = true
		for _, enabled := range enables {
			if dep, ok := strings.CutPrefix(enabled, "dep:"); ok {
				explicit[dep] = true
			}
		}
	}
	tables := []map[string]any{doc.Dependencies, doc.BuildDependencies}
	for _, platform := range doc.Target {
		tables = append(tables, platform.Dependencies, platform.BuildDependencies)
	}
	for _, deps := range tables {
		for name, value := range deps {
			if dep, ok := value.(map[string]any); ok && dep["optional"] == true && !explicit[name] {
				features[name] = true
			}
		}
	}
	return features
}

var tomlMismatch = regexp.MustCompile(`^cannot decode TOML (.+?) into `)

func cargoTOMLError(manifestPath string, err error) error {
	var de *toml.DecodeError
	if !errors.As(err, &de) {
		return fmt.Errorf("rust: %s: %s", manifestPath, strings.TrimPrefix(err.Error(), "toml: "))
	}
	row, _ := de.Position()
	key := []string(de.Key())
	msg := strings.TrimPrefix(de.Error(), "toml: ")
	if m := tomlMismatch.FindStringSubmatch(msg); m != nil {
		msg = "unexpected TOML " + m[1]
		if len(key) >= 2 {
			switch key[len(key)-1] {
			case "harness", "test", "bench", "proc-macro", "autolib", "autobins", "autotests", "autoexamples":
				msg = "must be true or false"
			case "name", "path", "workspace", "version", "edition", "description":
				msg = "must be a string"
			case "crate-type", "required-features":
				msg = "must be a list of strings"
			}
		}
	}
	if len(key) == 0 {
		return fmt.Errorf("rust: %s:%d: %s", manifestPath, row, msg)
	}
	return fmt.Errorf("rust: %s:%d: %s: %s", manifestPath, row, tomlKeyPath(key...), msg)
}

var tomlBareKey = regexp.MustCompile(`^[A-Za-z0-9_-]+$`)

func tomlKeyPath(parts ...string) string {
	out := make([]string, len(parts))
	for i, part := range parts {
		switch {
		case tomlBareKey.MatchString(part):
			out[i] = part
		case !strings.ContainsAny(part, "'\n\r"):
			out[i] = "'" + part + "'"
		default:
			out[i] = strconv.Quote(part)
		}
	}
	return strings.Join(out, ".")
}

func (doc *cargoTOML) cargoDepEntries(manifestPath string) (map[string]map[string]map[string]*cargoDepEntry, error) {
	out := make(map[string]map[string]map[string]*cargoDepEntry)
	add := func(table, cfg string, deps map[string]any, prefix ...string) error {
		for _, key := range slices.Sorted(maps.Keys(deps)) {
			keyPath := tomlKeyPath(append(append([]string{}, prefix...), key)...)
			entry, err := cargoDepEntryFrom(manifestPath, key, keyPath, deps[key])
			if err != nil {
				return err
			}
			entry.cfg = cfg
			if out[table] == nil {
				out[table] = make(map[string]map[string]*cargoDepEntry)
			}
			if out[table][key] == nil {
				out[table][key] = make(map[string]*cargoDepEntry)
			}
			out[table][key][cfg] = entry
		}
		return nil
	}
	plain := []struct {
		table string
		deps  func(p cargoTOMLPlatform) map[string]any
	}{
		{"dependencies", func(p cargoTOMLPlatform) map[string]any { return p.Dependencies }},
		{"dev-dependencies", func(p cargoTOMLPlatform) map[string]any { return p.DevDependencies }},
		{"build-dependencies", func(p cargoTOMLPlatform) map[string]any { return p.BuildDependencies }},
	}
	top := cargoTOMLPlatform{Dependencies: doc.Dependencies, DevDependencies: doc.DevDependencies, BuildDependencies: doc.BuildDependencies}
	for _, t := range plain {
		if err := add(t.table, "", t.deps(top), t.table); err != nil {
			return nil, err
		}
	}
	for _, cfg := range slices.Sorted(maps.Keys(doc.Target)) {
		for _, t := range plain {
			if err := add(t.table, cfg, t.deps(doc.Target[cfg]), "target", cfg, t.table); err != nil {
				return nil, err
			}
		}
	}
	if doc.Workspace != nil {
		if err := add("workspace", "", doc.Workspace.Dependencies, "workspace", "dependencies"); err != nil {
			return nil, err
		}
	}
	return out, nil
}

func cargoDepEntryFrom(manifestPath, key, keyPath string, value any) (*cargoDepEntry, error) {
	entry := &cargoDepEntry{key: key, keyPath: keyPath}
	switch v := value.(type) {
	case string:
		entry.version = v
		return entry, nil
	case map[string]any:
		str := func(field string) (*string, error) {
			raw, ok := v[field]
			if !ok {
				return nil, nil
			}
			s, ok := raw.(string)
			if !ok {
				return nil, fmt.Errorf("rust: %s: %s.%s must be a string", manifestPath, keyPath, field)
			}
			return &s, nil
		}
		version, err := str("version")
		if err != nil {
			return nil, err
		}
		if version != nil {
			entry.version = *version
		}
		if entry.depPath, err = str("path"); err != nil {
			return nil, err
		}
		if entry.pkg, err = str("package"); err != nil {
			return nil, err
		}
		entry.optional = v["optional"] == true
		if raw, ok := v["features"]; ok {
			list, isList := raw.([]any)
			for _, item := range list {
				feature, isText := item.(string)
				isList = isList && isText
				entry.features = append(entry.features, feature)
			}
			if !isList {
				return nil, fmt.Errorf("rust: %s: %s.features must be a list of strings", manifestPath, keyPath)
			}
		}
		if raw, ok := v["workspace"]; ok {
			b, bOK := raw.(bool)
			if !bOK {
				return nil, fmt.Errorf("rust: %s: %s.workspace must be true or false", manifestPath, keyPath)
			}
			entry.workspace = &b
		}
		return entry, nil
	default:
		return nil, fmt.Errorf("rust: %s: %s must be a version string or a table", manifestPath, keyPath)
	}
}
