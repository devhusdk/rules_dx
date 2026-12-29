package ruby

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

func testFolder(src string) string {
	stem := common.Stem(path.Base(src), SupportedExts)
	if isSpec(src) || !strings.HasSuffix(stem, "_test") && strings.HasPrefix(stem, "spec_") {
		return "spec"
	}
	return "test"
}

func misplaced(file string) bool {
	return !slices.Contains(strings.Split(path.Dir(file), "/"), testFolder(file))
}

func requireTestFolders(args language.GenerateArgs, rep common.Reporter) {
	for _, name := range common.TestFiles(args, TestKind, args.RegularFiles, func(name string) bool {
		return isSupported(name) && IsTestSource(args.Rel, name)
	}) {
		file := path.Join(args.Rel, name)
		if !misplaced(file) {
			continue
		}
		want := testFolder(file)
		dirs := strings.Split(path.Dir(file), "/")
		other := map[string]string{"spec": "test", "test": "spec"}[want]
		moved := path.Join(path.Dir(file), want, path.Base(file))
		for i, dir := range slices.Backward(dirs) {
			if dir == other {
				dirs[i] = want
				moved = path.Join(path.Join(dirs...), path.Base(file))
				break
			}
		}
		common.FailMisplacedTest(rep, languageName, args.Rel, file, want+"/", common.FreeTarget(args.Config, file, moved))
	}
}

func requireRailsTestFolders(args language.GenerateArgs, files []string, rep common.Reporter) {
	for _, name := range common.TestFiles(args, TestKind, files, func(name string) bool {
		return isSupported(name) && IsTestSource(args.Rel, name)
	}) {
		file := path.Join(args.Rel, name)
		if !misplaced(file) {
			continue
		}
		want := testFolder(file)
		inner := name
		for _, prefix := range []string{"app/", "test/", "spec/"} {
			inner = strings.TrimPrefix(inner, prefix)
		}
		common.FailMisplacedTest(rep, languageName, args.Rel, file, want+"/", common.FreeTarget(args.Config, file, path.Join(args.Rel, want, inner)))
	}
}
