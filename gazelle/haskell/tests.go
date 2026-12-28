package haskell

import (
	"path"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func testSources(args language.GenerateArgs) func(file string) bool {
	pkg := nearestPackage(args.Config, args.Rel)
	return func(file string) bool {
		return isSupported(file) && (IsTestSource(file) || pkg.testMain(path.Join(args.Rel, file)))
	}
}

func declaresMain(args language.GenerateArgs, file string, rep common.Reporter) bool {
	content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
	return ok && Parse(content).Main
}

func noticeUnrunTests(args language.GenerateArgs, owners *common.Owners, shared map[string]bool, tests, compiled func(file string) bool, rep common.Reporter) {
	for _, file := range args.RegularFiles {
		if compiled(file) && tests(file) && !shared[file] && len(owners.Of(file)) == 0 && !declaresMain(args, file, rep) {
			common.NoticeSkippedFile(path.Join(args.Rel, file), "declares no main, so no haskell_test runs it: import it from a test program")
		}
	}
}

func testSpec(args language.GenerateArgs, shared map[string]bool, compiled, tests func(file string) bool, rep common.Reporter) *common.TestSpec {
	return &common.TestSpec{
		Kind:       TestKind,
		IsSource:   func(file string) bool { return compiled(file) && tests(file) && !shared[file] },
		HoldsTests: func(file string) bool { return declaresMain(args, file, rep) },
		Name:       TestTargetName,
		Make: func(name, src string, _ []byte, parsed common.ParsedSource) (*rule.Rule, error) {
			r := rule.NewRule(TestKind, name)
			r.SetAttr("srcs", []string{src})
			setMainFunction(r, common.ExistingRule(args.File, TestKind, name), common.MustAs[string](parsed.Facts))
			return r, nil
		},
	}
}
