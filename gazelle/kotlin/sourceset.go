package kotlin

import (
	"errors"
	"io/fs"
	"log"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treesitter"

	"github.com/bazelbuild/bazel-gazelle/config"
)

const (
	commonSources     = "commonMain"
	commonTestSources = "commonTest"
	jvmSources        = "jvmMain"
	jvmTestSources    = "jvmTest"
)

var (
	builtSources     = []string{commonSources, jvmSources}
	unbuiltPlatforms = []string{"androidNative", "apple", "ios", "js", "linux", "macos", "mingw", "native", "nonJvm", "tvos", "unix", "wasm", "watchos", "web"}
)

var projectSets = &common.SourceSets{Base: joinedBase, Roots: joinedRoots, LeftOut: leftOut, TestProject: testProject, TestRoots: testRoots}

func testProject(c *config.Config, root string) string {
	set := path.Dir(root)
	project := path.Dir(set)
	if path.Base(project) == "src" && (jvmTestSet(path.Base(set)) || slices.Contains(testSetFolders(c, project), path.Base(set))) {
		return project
	}
	return ""
}

func testRoots(c *config.Config, project string) []string {
	if path.Base(project) != "src" {
		return nil
	}
	sets := common.Folders(c, project)
	shared := slices.Contains(sets, commonTestSources) || common.ListsTestsUnder(c, project, jvmTestSources)
	if !shared || !slices.Contains(sets, jvmTestSources) {
		return nil
	}
	added := testSetFolders(c, project)
	var roots []string
	for _, set := range sets {
		if jvmTestSet(set) || slices.Contains(added, set) {
			roots = append(roots, path.Join(set, languageName))
		}
	}
	return roots
}

func jvmTestSet(set string) bool {
	return strings.HasSuffix(set, "Test") && !strings.HasPrefix(set, "android") && !unbuilt(set)
}

func joinedBase(_ *config.Config, root string) string { return path.Dir(path.Dir(root)) }

func joinedRoots(c *config.Config, base string) []string {
	if path.Base(base) != "src" {
		return nil
	}
	var roots []string
	for _, set := range append(slices.Clone(builtSources), intermediates(c, base)...) {
		roots = append(roots, path.Join(set, languageName))
	}
	return roots
}

func leftOut(c *config.Config, rel string) bool {
	dirs := strings.Split(rel, "/")
	for i, dir := range dirs[1:] {
		if dirs[i] == "src" && (unbuilt(dir) || besideJVM(c, strings.Join(dirs[:i+1], "/"), dir)) {
			return true
		}
	}
	return inJVMlessModule(c, rel)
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

func isCommon(c *config.Config, dir, src string) bool {
	set, _, _ := strings.Cut(src, "/")
	if set == commonSources || set == commonTestSources {
		return true
	}
	return intermediate(set) && len(declarations(c, path.Join(dir, set)).expects) > 0
}

func intermediate(set string) bool {
	return strings.HasSuffix(set, "Main") && !slices.Contains(builtSources, set) && !strings.HasPrefix(set, "android") && !unbuilt(set)
}

func intermediates(c *config.Config, base string) []string {
	sets := common.Folders(c, base)
	if !slices.Contains(sets, jvmSources) {
		return nil
	}
	jvm := declarations(c, path.Join(base, jvmSources))
	shared := declarations(c, path.Join(base, commonSources))
	return slices.DeleteFunc(sets, func(set string) bool {
		if !intermediate(set) {
			return true
		}
		own := declarations(c, path.Join(base, set))
		actualizedByJVM := overlaps(own.expects, jvm.actuals)
		actualizesForJVM := slices.ContainsFunc(own.actuals, func(name string) bool {
			return slices.Contains(shared.expects, name) && !slices.Contains(jvm.actuals, name)
		})
		return !actualizedByJVM && !actualizesForJVM
	})
}

func besideJVM(c *config.Config, base, set string) bool {
	if !intermediate(set) || !slices.Contains(common.Folders(c, base), jvmSources) || slices.Contains(intermediates(c, base), set) {
		return false
	}
	jvm := declarations(c, path.Join(base, jvmSources))
	return overlaps(declarations(c, path.Join(base, set)).actuals, jvm.actuals)
}

func overlaps(a, b []string) bool {
	return slices.ContainsFunc(a, func(name string) bool { return slices.Contains(b, name) })
}

type declared struct{ expects, actuals []string }

func declarations(c *config.Config, set string) declared {
	return common.Cached(c, "kotlindeclarations", set, func() declared {
		var found declared
		root := filepath.Join(c.RepoRoot, filepath.FromSlash(path.Join(set, languageName)))
		walkErr := filepath.WalkDir(root, func(file string, entry fs.DirEntry, err error) error {
			if errors.Is(err, fs.ErrNotExist) || err == nil && (entry.IsDir() || !slices.Contains(SupportedExts, filepath.Ext(file))) {
				return nil
			}
			if err != nil {
				return err
			}
			content, err := os.ReadFile(file)
			if err != nil {
				return err
			}
			tree := treesitter.Parse(grammar(), content)
			defer tree.Release()
			if pkg, pkgErr := packageOf(tree); pkgErr == nil {
				for _, name := range declaredAs(tree, "expect") {
					found.expects = append(found.expects, common.JoinDot(pkg, name))
				}
				for _, name := range declaredAs(tree, "actual") {
					found.actuals = append(found.actuals, common.JoinDot(pkg, name))
				}
			}
			return nil
		})
		if walkErr != nil {
			log.Fatalf("kotlin: read source set %s: %v", set, walkErr)
		}
		return found
	})
}
