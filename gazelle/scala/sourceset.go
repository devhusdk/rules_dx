package scala

import (
	"path"
	"slices"
	"strconv"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	sharedSources   = "shared"
	jvmSources      = "jvm"
	versionedFolder = "scala-"
)

var defaultVersion string

var (
	builtSources   = []string{sharedSources, jvmSources}
	unbuiltSources = []string{"js", "native"}
)

var projectSets = &common.SourceSets{Base: joinedBase, Roots: joinedRoots, LeftOut: leftOut, TestProject: testProject, TestRoots: testRoots}

func crossProject(pkg string) (project, sources string, ok bool) {
	dirs := strings.Split(pkg, "/")
	for i, dir := range dirs[:len(dirs)-1] {
		if dirs[i+1] == "src" && (slices.Contains(builtSources, dir) || slices.Contains(unbuiltSources, dir)) {
			return strings.Join(dirs[:i], "/"), dir, true
		}
	}
	return "", "", false
}

func hasSources(c *config.Config, project, sources string) bool {
	return slices.Contains(common.Folders(c, path.Join(project, sources)), "src")
}

func joinedBase(c *config.Config, root string) string {
	set := path.Dir(root)
	if project, ok := projectOfSet(c, set, "main"); ok {
		return project
	}
	return set
}

func projectOfSet(c *config.Config, set, name string) (string, bool) {
	project, sources, ok := crossProject(set)
	return project, ok && set == path.Join(project, sources, "src", name) && hasSources(c, project, sharedSources) && hasSources(c, project, jvmSources)
}

func testProject(c *config.Config, root string) string {
	project, _ := projectOfSet(c, path.Dir(root), "test")
	return project
}

func testRoots(c *config.Config, project string) []string {
	return rootsOf(c, project, crossSets("test"))
}

func crossSets(name string) []string {
	var sets []string
	for _, sources := range builtSources {
		sets = append(sets, path.Join(sources, "src", name))
	}
	return sets
}

func joinedRoots(c *config.Config, base string) []string {
	sets := []string{""}
	if path.Base(path.Dir(base)) != "src" {
		sets = crossSets("main")
	}
	return rootsOf(c, base, sets)
}

func rootsOf(c *config.Config, base string, sets []string) []string {
	var roots []string
	for _, set := range sets {
		for _, dir := range common.Folders(c, path.Join(base, set)) {
			if dir == languageName || strings.HasPrefix(dir, versionedFolder) {
				roots = append(roots, path.Join(set, dir))
			}
		}
	}
	return roots
}

func leftOut(c *config.Config, rel string) bool {
	project, sources, ok := crossProject(rel)
	if ok && slices.Contains(unbuiltSources, sources) && slices.ContainsFunc(builtSources, func(built string) bool { return hasSources(c, project, built) }) {
		return true
	}
	dirs := strings.Split(rel, "/")
	for i, dir := range dirs {
		if version, versioned := strings.CutPrefix(dir, versionedFolder); versioned && i > 1 && dirs[i-2] == "src" {
			set := path.Join(dirs[:i]...)
			beside := func(folder string) bool { return slices.Contains(common.Folders(c, set), versionedFolder+folder) }
			return !compiles(version, projectVersion(c), beside)
		}
	}
	return false
}

func projectVersion(c *config.Config) string {
	if !common.Exists(c, "MODULE.bazel") {
		return defaultVersion
	}
	for _, tag := range common.ModuleTags(c.RepoRoot) {
		if tag.Class == "toolchain" && tag.Extension.Name == languageName && tag.Extension.File == "//scala:extensions.bzl" {
			if version, read := tag.String("scala_version"); read != common.TagStringAbsent {
				return version
			}
		}
	}
	return defaultVersion
}

func compiles(folder, version string, beside func(folder string) bool) bool {
	bound := strings.TrimRight(folder, "+-")
	wanted, known := numbers(bound)
	have, given := numbers(version)
	if !known || !given {
		return true
	}
	order := slices.Compare(have[:min(len(have), len(wanted))], wanted)
	switch folder[len(bound):] {
	case "":
		return order == 0
	case "+":
		return order >= 0
	case "-":
		return order < 0 || order == 0 && !beside(bound+"+")
	}
	return true
}

func numbers(version string) ([]int, bool) {
	var found []int
	for part := range strings.SplitSeq(version, ".") {
		number, err := strconv.Atoi(part)
		if err != nil {
			return nil, false
		}
		found = append(found, number)
	}
	return found, true
}

func sourceSets(from label.Label, providers, _, _ []label.Label) []label.Label {
	if _, compiled, _ := crossProject(from.Pkg); compiled == sharedSources && slices.Contains(providers, from) {
		return []label.Label{from}
	}
	var project string
	chosen := make(map[string]label.Label)
	for i, provider := range providers {
		in, sources, ok := crossProject(provider.Pkg)
		if !ok || i > 0 && in != project {
			return nil
		}
		project = in
		if _, twice := chosen[sources]; twice {
			return nil
		}
		chosen[sources] = provider
	}
	var out []label.Label
	for _, sources := range builtSources {
		if provider, ok := chosen[sources]; ok {
			out = append(out, provider)
		}
	}
	return out
}
