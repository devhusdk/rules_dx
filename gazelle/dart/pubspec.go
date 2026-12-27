package dart

import (
	"fmt"
	"regexp"
	"strings"

	"go.yaml.in/yaml/v3"
)

type Pubspec struct {
	Name    string
	Deps    map[string]bool
	DevDeps map[string]bool
	Flutter bool
	Bundle  Bundle
}

type Bundle struct {
	Material bool
	Assets   []BundledFile
	Shaders  []BundledFile
	Families []FontFamily
}

type BundledFile struct {
	Path    string
	Limited bool
}

type FontFamily struct {
	Name  string `yaml:"family"`
	Fonts []Font `yaml:"fonts"`
}

type Font struct {
	Asset  string `yaml:"asset"`
	Weight int    `yaml:"weight"`
	Style  string `yaml:"style"`
}

type manifest struct {
	Name            string    `yaml:"name"`
	Dependencies    yaml.Node `yaml:"dependencies"`
	DevDependencies yaml.Node `yaml:"dev_dependencies"`
	Flutter         struct {
		Material bool          `yaml:"uses-material-design"`
		Assets   []BundledFile `yaml:"assets"`
		Shaders  []BundledFile `yaml:"shaders"`
		Fonts    []FontFamily  `yaml:"fonts"`
	} `yaml:"flutter"`
}

func (f *BundledFile) UnmarshalYAML(node *yaml.Node) error {
	if node.Kind == yaml.ScalarNode {
		f.Path = node.Value
		return nil
	}
	fields := map[string]yaml.Node{}
	if err := node.Decode(&fields); err != nil {
		return err
	}
	name := fields["path"]
	f.Path, f.Limited = name.Value, len(fields) > 1
	return nil
}

var packageNameRE = regexp.MustCompile(`^[a-z_][a-z0-9_]*$`)

var reservedWords = map[string]bool{}

func init() {
	for w := range strings.FieldsSeq(`abstract as assert async await break case catch class const continue covariant default deferred do dynamic else enum export extends extension external factory false final finally for function get hide if implements import in interface is late library mixin new null of on operator part required rethrow return sealed set show static super switch sync this throw true try typedef var void while with yield`) {
		reservedWords[w] = true
	}
}

func ValidPackageName(name string) error {
	switch {
	case !packageNameRE.MatchString(name):
		return fmt.Errorf("%q is not a valid pub package name; use lowercase letters, digits and underscores, not starting with a digit", name)
	case reservedWords[name]:
		return fmt.Errorf("%q is a Dart reserved word; rename the package", name)
	}
	return nil
}

func declared(key string, node yaml.Node) (map[string]yaml.Node, error) {
	packages := map[string]yaml.Node{}
	if node.IsZero() || node.ShortTag() == "!!null" {
		return packages, nil
	}
	if err := node.Decode(&packages); err != nil {
		return nil, fmt.Errorf("line %d: %s must map package names to versions", node.Line, key)
	}
	return packages, nil
}

func names(packages map[string]yaml.Node) map[string]bool {
	out := make(map[string]bool, len(packages))
	for name := range packages {
		out[name] = true
	}
	return out
}

func isFlutterSDK(node yaml.Node) bool {
	var source struct {
		SDK string `yaml:"sdk"`
	}
	return node.Decode(&source) == nil && source.SDK == "flutter"
}

func ParsePubspec(content []byte) (*Pubspec, error) {
	var m manifest
	if err := yaml.Unmarshal(content, &m); err != nil {
		return nil, err
	}
	if m.Name == "" {
		return nil, fmt.Errorf("the pub manifest has no name")
	}
	if err := ValidPackageName(m.Name); err != nil {
		return nil, err
	}
	deps, err := declared("dependencies", m.Dependencies)
	if err != nil {
		return nil, err
	}
	devDeps, err := declared("dev_dependencies", m.DevDependencies)
	if err != nil {
		return nil, err
	}
	return &Pubspec{
		Name:    m.Name,
		Deps:    names(deps),
		DevDeps: names(devDeps),
		Flutter: isFlutterSDK(deps["flutter"]),
		Bundle:  Bundle{Material: m.Flutter.Material, Assets: m.Flutter.Assets, Shaders: m.Flutter.Shaders, Families: m.Flutter.Fonts},
	}, nil
}
