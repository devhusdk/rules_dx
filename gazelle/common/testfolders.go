package common

import (
	"path"
	"slices"

	"github.com/bazelbuild/bazel-gazelle/language"
)

func TestFiles(args language.GenerateArgs, kind string, files []string, isTest func(name string) bool) []string {
	var tests []string
	for _, name := range files {
		if isTest(name) {
			tests = append(tests, name)
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Kind() != kind {
				continue
			}
			for _, name := range LocalSources(args.File, r, "srcs") {
				if isTest(name) && IsFile(args.Config, path.Join(args.Rel, name)) {
					tests = append(tests, name)
				}
			}
		}
	}
	slices.Sort(tests)
	return slices.Compact(tests)
}

func FailMisplacedTest(rep Reporter, language, rel, file, folder, moved string) {
	rep.Fail(InPackage(rel), "%s: %s: %s is a test, and it belongs under %s: git mv %s %s", language, rel, file, folder, file, moved)
}
