package kotlin

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	commonSources     = "commonMain"
	commonTestSources = "commonTest"
	jvmTestSources    = "jvmTest"
)

var (
	builtSources     = []string{commonSources, "jvmMain"}
	unbuiltPlatforms = []string{"androidNative", "apple", "ios", "js", "linux", "macos", "mingw", "native", "nonJvm", "tvos", "unix", "wasm", "watchos", "web"}
)

var projectSets = &common.SourceSets{Base: joinedBase, Roots: joinedRoots, LeftOut: leftOut, TestProject: testProject, TestRoots: testRoots}

func testProject(_ *config.Config, root string) string {
	set := path.Dir(root)
	if project := path.Dir(set); jvmTestSet(path.Base(set)) && path.Base(project) == "src" {
		return project
	}
	return ""
}

func testRoots(c *config.Config, project string) []string {
	if path.Base(project) != "src" {
		return nil
	}
	sets := common.Folders(c, project)
	if !slices.Contains(sets, commonTestSources) || !slices.Contains(sets, jvmTestSources) {
		return nil
	}
	var roots []string
	for _, set := range sets {
		if jvmTestSet(set) {
			roots = append(roots, path.Join(set, languageName))
		}
	}
	return roots
}

func jvmTestSet(set string) bool {
	return strings.HasSuffix(set, "Test") && !strings.HasPrefix(set, "android") && !unbuilt(set)
}

func joinedBase(_ *config.Config, root string) string { return path.Dir(path.Dir(root)) }

func joinedRoots(_ *config.Config, base string) []string {
	if path.Base(base) != "src" {
		return nil
	}
	var roots []string
	for _, set := range builtSources {
		roots = append(roots, path.Join(set, languageName))
	}
	return roots
}

func leftOut(_ *config.Config, rel string) bool {
	dirs := strings.Split(rel, "/")
	for i, dir := range dirs[1:] {
		if dirs[i] == "src" && unbuilt(dir) {
			return true
		}
	}
	return false
}

func unbuilt(set string) bool {
	platform, isMain := strings.CutSuffix(set, "Main")
	if !isMain {
		var isTest bool
		if platform, isTest = strings.CutSuffix(set, "Test"); !isTest {
			return false
		}
	}
	return slices.ContainsFunc(unbuiltPlatforms, func(name string) bool {
		target, ok := strings.CutPrefix(platform, name)
		return ok && (target == "" || !common.StartsLower(target))
	})
}

func isCommon(src string) bool {
	set, _, _ := strings.Cut(src, "/")
	return set == commonSources || set == commonTestSources
}
