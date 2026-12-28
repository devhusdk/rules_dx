package python

import (
	"path"
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const djangoProgram = "manage.py"

func testSources(args language.GenerateArgs, sources []string) map[string]bool {
	tests := make(map[string]bool)
	for _, src := range sources {
		if !IsTestFile(path.Join(args.Rel, src)) || djangoRuns(args.Config, args.Rel) && holdsTestCases(filepath.Join(args.Dir, src)) {
			continue
		}
		tests[src] = true
	}
	return tests
}

func holdsTestCases(file string) bool {
	content, err := common.ReadSource(file)
	return err == nil && ParseModule(content).TestCases
}

func djangoRuns(c *config.Config, rel string) bool {
	for dir := range common.Ancestors(rel) {
		if common.Cached(c, "django tests", dir, func() bool { return testsDjango(common.BuildFile(c, dir)) }) {
			return true
		}
	}
	return false
}

func testsDjango(file *rule.File) bool {
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool {
		return r.Kind() == testKind && slices.Contains(common.BinaryMain(file, r), djangoProgram) && slices.Contains(r.AttrStrings("args"), "test")
	})
}

func projectDir(c *config.Config, rel string) string {
	for dir := range common.Ancestors(rel) {
		if common.IsFile(c, path.Join(dir, "pyproject.toml")) {
			return dir
		}
	}
	return ""
}
