package python

import (
	"path/filepath"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const djangoProgram = "manage.py"

const djangoPattern = "--pattern=*_test.py"

type djangoTest struct {
	label   string
	pattern bool
}

func testSources(args language.GenerateArgs, sources []string, rep common.Reporter) map[string]bool {
	tests := make(map[string]bool)
	for _, src := range sources {
		if !IsTestFile(src) {
			continue
		}
		django, found := djangoAbove(args.Config, args.Rel)
		if found && holdsTestCases(filepath.Join(args.Dir, src)) {
			if !django.pattern {
				rep.Fail(common.InPackage(args.Rel), "python: %s: %s runs %s through manage.py test, which only finds test*.py: add %q to its args", args.Rel, django.label, src, djangoPattern)
			}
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

func djangoAbove(c *config.Config, rel string) (djangoTest, bool) {
	for dir := range common.Ancestors(rel) {
		found := common.Cached(c, "django tests", dir, func() *djangoTest { return djangoTestIn(dir, common.BuildFile(c, dir)) })
		if found != nil {
			return *found, true
		}
	}
	return djangoTest{}, false
}

func djangoTestIn(dir string, file *rule.File) *djangoTest {
	if file == nil {
		return nil
	}
	for _, r := range file.Rules {
		args := r.AttrStrings("args")
		if r.Kind() == testKind && slices.Contains(common.BinaryMain(file, r), djangoProgram) && slices.Contains(args, "test") {
			return &djangoTest{label: "//" + dir + ":" + r.Name(), pattern: slices.Contains(args, djangoPattern)}
		}
	}
	return nil
}
