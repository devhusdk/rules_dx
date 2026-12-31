package python

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var SupportedExts = []string{".py", ".pyi"}

var TestSourceExts = []string{".py"}

const (
	testPrefix = "test_"
	testFolder = "tests"
)

func IsTestFile(file string) bool {
	return common.HasExt(file, TestSourceExts) && strings.HasPrefix(path.Base(file), testPrefix) && underTests(file)
}

func underTests(file string) bool {
	return slices.Contains(strings.Split(path.Dir(file), "/"), testFolder)
}

func namedLikeTest(file string) bool {
	base := path.Base(file)
	return common.HasExt(base, TestSourceExts) && !IsTestFile(file) &&
		(strings.HasPrefix(base, "test") || strings.HasSuffix(ModuleName(base), "_test"))
}

func misnamedTest(file string, module Module) bool {
	if !namedLikeTest(file) {
		return false
	}
	base := path.Base(file)
	if strings.HasPrefix(base, testPrefix) || strings.HasSuffix(ModuleName(base), "_test") {
		return module.DefinesTests || module.RunsMain
	}
	return module.TestCases
}

func testMove(c *config.Config, file, project string) string {
	stem := strings.TrimSuffix(strings.TrimPrefix(ModuleName(path.Base(file)), "test"), "_test")
	stem = strings.TrimPrefix(stem, "_")
	if stem == "" || stem == "s" {
		stem = path.Base(path.Dir(file))
	}
	if stem == "." {
		stem = "main"
	}
	name := testPrefix + stem + ".py"
	if underTests(file) {
		return "git mv " + file + " " + common.FreeTarget(c, file, path.Join(path.Dir(file), name))
	}
	return common.TestFolderMove(file, common.FreeTarget(c, file, path.Join(project, testFolder, name)))
}

func IsConftest(name string) bool { return path.Base(name) == "conftest.py" }

func ModuleName(name string) string { return common.Stem(name, SupportedExts) }

func TargetName(name string) (string, error) { return common.Normalize(ModuleName(name)) }

func sourceTargetName(src string) (string, error) {
	return TargetName(strings.ReplaceAll(src, "/", "-"))
}

type Claimant = common.Claimant

func apartFromOtherLanguages(args language.GenerateArgs, name string) string {
	if slices.ContainsFunc(args.OtherGen, func(r *rule.Rule) bool {
		_, own := pythonKinds[r.Kind()]
		return r.Name() == name && !own
	}) {
		return name + "_" + languageName
	}
	return name
}
