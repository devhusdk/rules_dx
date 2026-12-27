package common

import (
	"encoding/json"
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/pelletier/go-toml/v2"
)

var mavenPackagingTypes = []string{
	"aar", "bundle", "dll", "dylib", "eclipse-plugin", "exe", "hk2-jar", "jar", "json",
	"maven-plugin", "orbit", "pom", "scala-jar", "so", "test-jar",
}

type mavenManifest struct {
	packages map[string][]string
	classes  map[string][]string
	listed   map[string]bool
}

func parseMavenManifest(content []byte, _ string) (externalManifest, error) {
	var lock struct {
		Packages            map[string][]string            `json:"packages"`
		SplitPackageClasses map[string]map[string][]string `json:"split_package_classes"`
	}
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	if lock.Packages == nil {
		return nil, fmt.Errorf("no packages map; pin it with rules_jvm_external lock format v2 or later")
	}
	m := &mavenManifest{packages: map[string][]string{}, classes: map[string][]string{}}
	for coord, pkgs := range lock.Packages {
		addTarget(m.packages, pkgs, MavenTargetName(coord))
	}
	for coord, split := range lock.SplitPackageClasses {
		for pkg, names := range split {
			classes := make([]string, 0, len(names))
			for _, name := range names {
				classes = append(classes, pkg+"."+name)
			}
			addTarget(m.classes, classes, MavenTargetName(coord))
		}
	}
	for _, owners := range []map[string][]string{m.packages, m.classes} {
		for _, targets := range owners {
			sort.Strings(targets)
		}
	}
	return m, nil
}

func addTarget(owners map[string][]string, names []string, target string) {
	for _, name := range names {
		if !slices.Contains(owners[name], target) {
			owners[name] = append(owners[name], target)
		}
	}
}

func listMavenLibraries(m externalManifest, catalog []byte) (externalManifest, error) {
	var parsed struct {
		Libraries map[string]any `toml:"libraries"`
	}
	if err := toml.Unmarshal(catalog, &parsed); err != nil {
		return nil, err
	}
	listed := map[string]bool{}
	for _, library := range parsed.Libraries {
		if module := catalogModule(library); module != "" {
			listed[MavenTargetName(module)] = true
		}
	}
	read := MustAs[*mavenManifest](m)
	return &mavenManifest{packages: read.packages, classes: read.classes, listed: listed}, nil
}

func catalogModule(library any) string {
	if notation, ok := library.(string); ok {
		parts := strings.SplitN(notation, ":", 3)
		return strings.Join(parts[:min(len(parts), 2)], ":")
	}
	table := As[map[string]any](library)
	if module, ok := table["module"].(string); ok {
		return module
	}
	group := As[string](table["group"])
	name := As[string](table["name"])
	if group == "" || name == "" {
		return ""
	}
	return group + ":" + name
}

func MavenTargetName(coord string) string {
	parts := strings.Split(coord, ":")
	if len(parts) < 2 {
		return mavenEscape(coord)
	}
	out := parts[0] + ":" + parts[1]
	if len(parts) >= 4 {
		if packaging := parts[2]; packaging != "" && !slices.Contains(mavenPackagingTypes, packaging) {
			out += ":" + packaging
		}
		if classifier := parts[3]; classifier != "" && classifier != "sources" && classifier != "natives" {
			out += ":" + classifier
		}
	}
	return mavenEscape(out)
}

var mavenEscaper = strings.NewReplacer(".", "_", "-", "_", ":", "_", "/", "_", "+", "_", "$", "_", "[", "", "]", "")

func mavenEscape(s string) string {
	s = mavenEscaper.Replace(s)
	s, _, _ = strings.Cut(s, ",")
	return s
}

func (m *mavenManifest) owners(pkg, class string, all []string) []string {
	for _, name := range []string{class, pkg + ".package"} {
		if found := m.classes[name]; len(found) > 0 {
			return found
		}
	}
	return all
}

func (m *mavenManifest) Lookup(repo, name string) ([]label.Label, string) {
	names := append([]string{name}, JVMCandidates(name)...)
	for i, key := range names {
		targets := m.packages[key]
		if len(targets) == 0 {
			continue
		}
		if i > 0 {
			targets = m.owners(key, names[i-1], targets)
		}
		if listed := slices.DeleteFunc(slices.Clone(targets), func(t string) bool { return !m.listed[t] }); len(listed) > 0 {
			targets = listed
		}
		labels := make([]label.Label, 0, len(targets))
		for _, t := range targets {
			labels = append(labels, label.New(repo, "", t))
		}
		return labels, ""
	}
	return nil, ""
}
