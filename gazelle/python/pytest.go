package python

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/pelletier/go-toml/v2"
)

const (
	pytestName    = "pytest_config"
	pytestExt     = "python_pytest"
	filegroupKind = "filegroup"
)

var pytestFiles = []struct {
	name  string
	holds func(content []byte) (bool, error)
}{
	{"pytest.toml", always},
	{".pytest.toml", always},
	{"pytest.ini", always},
	{".pytest.ini", always},
	{"pyproject.toml", pytestTable},
	{"tox.ini", iniSection("[pytest]")},
	{"setup.cfg", iniSection("[tool:pytest]")},
}

func always([]byte) (bool, error) { return true, nil }

func pytestTable(content []byte) (bool, error) {
	var project struct {
		Tool struct {
			Pytest map[string]any `toml:"pytest"`
		} `toml:"tool"`
	}
	err := toml.Unmarshal(content, &project)
	return project.Tool.Pytest != nil, err
}

func iniSection(header string) func([]byte) (bool, error) {
	return func(content []byte) (bool, error) {
		for line := range strings.Lines(string(content)) {
			if strings.TrimRight(line, " \t\r\n") == header {
				return true, nil
			}
		}
		return false, nil
	}
}

type pytestState struct {
	rel      string
	file     string
	settings []string
}

func configurePytest(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	state := *pytestAt(c)
	if old := anyRuleNamed(f, pytestName); old == nil || generatedPytestRule(old) {
		for _, candidate := range pytestFiles {
			file := path.Join(rel, candidate.name)
			if !common.IsFile(c, file) {
				continue
			}
			content, err := common.ReadSource(filepath.Join(c.RepoRoot, file))
			holds := false
			if err == nil {
				holds, err = candidate.holds(content)
			}
			if err != nil {
				rep.Fail(common.InPackage(rel), "python: %s: read pytest settings: %v", file, err)
				continue
			}
			if holds {
				module, settingsErr := pytestDjangoSettings(candidate.name, content)
				if settingsErr != nil {
					rep.Fail(common.InPackage(rel), "python: %s: read pytest settings: %v", file, settingsErr)
					continue
				}
				state.rel, state.file, state.settings = rel, candidate.name, nil
				if dottedName.MatchString(module) {
					state.settings = []string{module}
				}
				break
			}
		}
	}
	c.Exts[pytestExt] = &state
}

func pytestDjangoSettings(name string, content []byte) (string, error) {
	if path.Ext(name) == ".toml" {
		var file struct {
			Pytest map[string]any `toml:"pytest"`
			Tool   struct {
				Pytest map[string]any `toml:"pytest"`
			} `toml:"tool"`
		}
		if err := toml.Unmarshal(content, &file); err != nil {
			return "", err
		}
		table := file.Pytest
		if name == "pyproject.toml" {
			table = file.Tool.Pytest
		}
		if nested, ok := table["ini_options"].(map[string]any); ok {
			table = nested
		}
		if module, ok := table[djangoSettingsVariable].(string); ok {
			return module, nil
		}
		return "", nil
	}
	header := "[pytest]"
	if name == "setup.cfg" {
		header = "[tool:pytest]"
	}
	within := false
	for line := range strings.Lines(string(content)) {
		trimmed := strings.TrimRight(line, " \t\r\n")
		if strings.HasPrefix(trimmed, "[") {
			within = trimmed == header
		} else if i := strings.IndexAny(trimmed, "=:"); within && i >= 0 && strings.TrimSpace(trimmed[:i]) == djangoSettingsVariable {
			return strings.TrimSpace(trimmed[i+1:]), nil
		}
	}
	return "", nil
}

func anyRuleNamed(f *rule.File, name string) *rule.Rule {
	if f == nil {
		return nil
	}
	if i := slices.IndexFunc(f.Rules, func(r *rule.Rule) bool { return r.Name() == name }); i >= 0 {
		return f.Rules[i]
	}
	return nil
}

func pytestAt(c *config.Config) *pytestState {
	if c == nil {
		return &pytestState{}
	}
	if state := common.As[*pytestState](c.Exts[pytestExt]); state != nil {
		return state
	}
	return &pytestState{}
}

func generatedPytestRule(r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if r.Kind() != filegroupKind || r.Name() != pytestName || len(srcs) != 1 {
		return false
	}
	for _, candidate := range pytestFiles {
		if candidate.name == srcs[0] {
			return true
		}
	}
	return false
}

func (s *pytestState) bindsIn(rel string) bool { return s.file != "" && s.rel == rel }

func (s *pytestState) label(rel string) string {
	if s.rel == rel {
		return ":" + pytestName
	}
	return "//" + s.rel + ":" + pytestName
}

func (s *pytestState) data(rel string, beside []string) []string {
	if s.file == "" || s.rel == rel && slices.Contains(beside, s.file) {
		return beside
	}
	return append(slices.Clone(beside), s.label(rel))
}

func pytestRule(state *pytestState) *rule.Rule {
	r := rule.NewRule(filegroupKind, pytestName)
	r.SetAttr("srcs", []string{state.file})
	r.SetAttr("visibility", []string{"//" + state.rel + ":__subpackages__"})
	return r
}

func ownsPytestLabel(entry string, kind common.EntryKind) bool {
	return kind == common.MissingEntry || kind == common.LabelEntry && strings.HasSuffix(entry, ":"+pytestName)
}
