package common

import (
	"encoding/json"
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
)

var mavenPackagingTypes = []string{
	"aar", "bundle", "dll", "dylib", "eclipse-plugin", "exe", "hk2-jar", "jar", "json",
	"maven-plugin", "orbit", "pom", "scala-jar", "so", "test-jar",
}

type mavenManifest struct {
	packages map[string][]string
	classes  map[string][]string
	direct   map[string]bool
}

func parseMavenManifest(content []byte, _ string) (externalManifest, error) {
	var lock struct {
		Packages map[string][]string            `json:"packages"`
		Split    map[string]map[string][]string `json:"split_package_classes"`
		Direct   []string                       `json:"direct_artifacts"`
	}
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	if lock.Packages == nil {
		return nil, fmt.Errorf("no packages map; pin it with rules_jvm_external lock format v2 or later")
	}
	m := &mavenManifest{packages: map[string][]string{}, classes: map[string][]string{}, direct: map[string]bool{}}
	add := func(targets map[string][]string, name, target string) {
		if !slices.Contains(targets[name], target) {
			targets[name] = append(targets[name], target)
		}
	}
	for coord, pkgs := range lock.Packages {
		for _, pkg := range pkgs {
			add(m.packages, pkg, MavenTargetName(coord))
		}
	}
	for coord, pkgs := range lock.Split {
		for pkg, classes := range pkgs {
			for _, class := range classes {
				add(m.classes, pkg+"."+class, MavenTargetName(coord))
			}
		}
	}
	for _, coord := range lock.Direct {
		m.direct[MavenTargetName(coord)] = true
	}
	for _, named := range []map[string][]string{m.packages, m.classes} {
		for _, targets := range named {
			sort.Strings(targets)
		}
	}
	return m, nil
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

func (m *mavenManifest) Lookup(repo, name string) ([]label.Label, string) {
	for _, key := range append([]string{name}, JVMCandidates(name)...) {
		targets := m.packages[key]
		if len(targets) == 0 {
			continue
		}
		if len(targets) > 1 {
			targets = m.withClass(key, name, targets)
		}
		labels := make([]label.Label, 0, len(targets))
		for _, t := range targets {
			labels = append(labels, label.New(repo, "", t))
		}
		return labels, ""
	}
	return nil, ""
}

func (m *mavenManifest) withClass(pkg, name string, targets []string) []string {
	rest, ok := strings.CutPrefix(name, pkg+".")
	if !ok {
		return targets
	}
	class, _, _ := strings.Cut(rest, ".")
	owners := m.classes[pkg+"."+class]
	if len(owners) == 0 {
		return targets
	}
	var direct []string
	for _, owner := range owners {
		if m.direct[owner] {
			direct = append(direct, owner)
		}
	}
	if len(direct) == 1 {
		return direct
	}
	return owners
}
