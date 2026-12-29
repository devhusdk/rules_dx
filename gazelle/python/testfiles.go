package python

import (
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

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
	return file != nil && slices.ContainsFunc(file.Rules, func(r *rule.Rule) bool { return isDjangoTest(file, r) })
}

func isDjangoTest(file *rule.File, r *rule.Rule) bool {
	return r.Kind() == testKind && slices.Contains(common.BinaryMain(file, r), djangoProgram) && slices.Contains(r.AttrStrings("args"), "test")
}

func djangoTestModules(args language.GenerateArgs, pkgDotted string) ([]Import, error) {
	tree := common.SourceTree{FS: os.DirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	discovered := func(name string) bool {
		return isPythonFile(name) && strings.HasPrefix(path.Base(name), testPrefix)
	}
	files := slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool { return !discovered(name) })
	for _, dir := range args.Subdirs {
		below, err := tree.TreeWithPackages(dir, discovered)
		if err != nil {
			return nil, err
		}
		files = append(files, below...)
	}
	var modules []Import
	for _, file := range files {
		if holdsTestCases(filepath.Join(args.Dir, file)) {
			modules = append(modules, Import{Module: strings.TrimPrefix(moduleName(file, pkgDotted), "."), Optional: true})
		}
	}
	return modules, nil
}

func projectDir(c *config.Config, rel string) string {
	for dir := range common.Ancestors(rel) {
		if common.IsFile(c, path.Join(dir, "pyproject.toml")) {
			return dir
		}
	}
	return ""
}
