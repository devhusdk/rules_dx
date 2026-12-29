package swift

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

func requireTestFolders(args language.GenerateArgs, rep common.Reporter) {
	for _, name := range common.TestFiles(args, TestKind, args.RegularFiles, func(name string) bool {
		return isSupported(name) && IsTestSource(name)
	}) {
		file := path.Join(args.Rel, name)
		if inTestsFolder(file) || inPathedTestTarget(args, path.Dir(file)) {
			continue
		}
		moved := path.Dir(file)
		if path.Base(moved) != "Tests" {
			moved = path.Join(moved, "Tests")
		}
		moved = path.Join(moved, common.Stem(path.Base(file), SupportedExts), path.Base(file))
		common.FailMisplacedTest(rep, languageName, args.Rel, file, "Tests/<Name>Tests/", common.FreeTarget(args.Config, file, moved))
	}
}

func inTestsFolder(file string) bool {
	dirs := strings.Split(path.Dir(file), "/")
	for i := range len(dirs) - 1 {
		if dirs[i] == "Tests" && strings.HasSuffix(dirs[i+1], "Tests") {
			return true
		}
	}
	return false
}

func inPathedTestTarget(args language.GenerateArgs, dir string) bool {
	_, targets, _ := targetsAbove(args.Config, args.Rel)
	for above := range common.Ancestors(dir) {
		if target, ok := targets.roots[above]; ok {
			return target.kind == TestKind && target.path != ""
		}
	}
	return false
}
