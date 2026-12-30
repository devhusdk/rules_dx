package common

import (
	"encoding/json"
	"fmt"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/pelletier/go-toml/v2"
)

var mavenPackagingTypes = []string{
	"aar", "bundle", "dll", "dylib", "eclipse-plugin", "exe", "hk2-jar", "jar", "json",
	"maven-plugin", "orbit", "pom", "scala-jar", "so", "test-jar",
}

const (
	kotlinTestJupiter = "kotlin.test.junit5"
	kotlinTestJUnit4  = "kotlin.test.junit"
)

var kotlinTestFrameworks = []string{kotlinTestJupiter, kotlinTestJUnit4, "kotlin.test.testing"}

var kotlinTestAnnotations = []string{"AfterTest", "BeforeTest", "Ignore", "Test", "*"}

type mavenManifest struct {
	groups     map[string]string
	packages   map[string][]string
	classes    map[string][]string
	listed     map[string]bool
	bundles    map[string][]string
	locked     map[string]bool
	processors map[string][]string
}

func KotlinTestAnnotationOwners(c *config.Config, names []string) []string {
	var out []string
	for _, owner := range []struct{ framework, annotation string }{
		{kotlinTestJupiter, junitJupiter + ".Test"},
		{kotlinTestJUnit4, "org.junit.Test"},
	} {
		if !hasMavenPackage(c, owner.framework) {
			continue
		}
		if slices.ContainsFunc(names, func(name string) bool {
			annotation, ok := strings.CutPrefix(name, kotlinTest+".")
			return ok && slices.Contains(kotlinTestAnnotations, annotation)
		}) {
			out = append(out, owner.annotation)
		}
		break
	}
	return out
}

func parseMavenManifest(content []byte, _ string) (externalManifest, error) {
	var lock struct {
		Artifacts map[string]struct {
			Shasums map[string]string `json:"shasums"`
			Version string            `json:"version"`
		} `json:"artifacts"`
		Packages map[string][]string            `json:"packages"`
		Split    map[string]map[string][]string `json:"split_package_classes"`
		Services map[string]map[string][]string `json:"services"`
	}
	if err := json.Unmarshal(content, &lock); err != nil {
		return nil, err
	}
	if lock.Packages == nil {
		return nil, fmt.Errorf("no packages map; pin it with rules_jvm_external lock format v2 or later")
	}
	m := &mavenManifest{packages: map[string][]string{}, classes: map[string][]string{}, processors: map[string][]string{}, groups: map[string]string{}}
	for coord, services := range lock.Services {
		if classes := services[annotationProcessorService]; len(classes) > 0 {
			m.processors[MavenTargetName(coord)] = classes
		}
	}
	add := func(targets map[string][]string, name, target string) {
		if !slices.Contains(targets[name], target) {
			targets[name] = append(targets[name], target)
		}
	}
	for coord, artifact := range lock.Artifacts {
		if m.locked == nil {
			m.locked = map[string]bool{}
		}
		target := MavenTargetName(coord)
		m.locked[target] = true
		m.locked[target+"_"+mavenEscape(artifact.Version)] = true
		for kind := range artifact.Shasums {
			m.locked[target+"_"+mavenEscape(kind)] = true
		}
	}
	for coord, pkgs := range lock.Packages {
		group, _, _ := strings.Cut(coord, ":")
		m.groups[MavenTargetName(coord)] = group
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
	for _, named := range []map[string][]string{m.packages, m.classes} {
		for _, targets := range named {
			sort.Strings(targets)
		}
	}
	for _, framework := range kotlinTestFrameworks {
		if targets := m.packages[framework]; len(targets) > 0 {
			for _, annotation := range kotlinTestAnnotations {
				m.packages["kotlin.test."+annotation] = targets
			}
			break
		}
	}
	return m, nil
}

func listMavenLibraries(m externalManifest, catalog []byte) (externalManifest, error) {
	var parsed struct {
		Libraries map[string]any      `toml:"libraries"`
		Bundles   map[string][]string `toml:"bundles"`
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
	bundles := map[string][]string{}
	for name, aliases := range parsed.Bundles {
		for _, alias := range aliases {
			if module := catalogModule(parsed.Libraries[alias]); module != "" {
				bundles[name] = append(bundles[name], MavenTargetName(module))
			}
		}
	}
	out := *MustAs[*mavenManifest](m)
	out.listed, out.bundles = listed, bundles
	return &out, nil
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

func (m *mavenManifest) Conjoined(name string) bool {
	return name == kotlinTest+".*" && len(m.packages[name]) > 0
}

func (m *mavenManifest) Lookup(repo, name string) ([]label.Label, string) {
	if frameworks := m.packages[name]; m.Conjoined(name) {
		return append(m.labels(repo, kotlinTest, frameworks), m.labels(repo, kotlinTest, m.packages[kotlinTest])...), ""
	}
	keys := append([]string{name}, JVMCandidates(name)...)
	if top, member, ok := strings.Cut(name, "."); ok && member != "*" && !strings.Contains(member, ".") {
		keys = append(keys, top)
	}
	for _, key := range keys {
		targets := m.packages[key]
		if len(targets) == 0 {
			continue
		}
		if len(targets) > 1 {
			targets = m.withClass(key, name, targets)
		}
		return m.labels(repo, key, targets), ""
	}
	return nil, ""
}

func (m *mavenManifest) Objects(repo, name string) []label.Label {
	keys := JVMCandidates(name)
	if len(keys) == 0 {
		return nil
	}
	object := keys[len(keys)-1]
	pkg := object[:max(strings.LastIndexByte(object, '.'), 0)]
	if owners := m.classes[object]; len(owners) > 0 {
		return m.labels(repo, pkg, owners)
	}
	owners := m.packages[pkg]
	if len(owners) != 1 || slices.ContainsFunc(strings.Split(name, "."), isJVMClass) {
		return nil
	}
	return m.labels(repo, pkg, owners)
}

func (m *mavenManifest) labels(repo, pkg string, targets []string) []label.Label {
	if listed := slices.DeleteFunc(slices.Clone(targets), func(t string) bool { return !m.listed[t] }); len(listed) > 0 {
		targets = listed
	}
	if named := slices.DeleteFunc(slices.Clone(targets), func(t string) bool { return !groupNames(m.groups[t], pkg) }); len(named) == 1 {
		targets = named
	}
	labels := make([]label.Label, 0, len(targets))
	for _, t := range targets {
		labels = append(labels, label.New(repo, "", t))
	}
	return labels
}

func groupNames(group, pkg string) bool {
	return pkg != "" && (pkg == group || strings.HasPrefix(pkg, group+"."))
}

func (m *mavenManifest) withClass(pkg, name string, targets []string) []string {
	rest, ok := strings.CutPrefix(name, pkg+".")
	if !ok {
		return targets
	}
	class, _, _ := strings.Cut(rest, ".")
	for _, known := range []string{class, "package"} {
		if owners := m.classes[pkg+"."+known]; len(owners) > 0 {
			return owners
		}
	}
	return targets
}
