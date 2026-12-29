package perl

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const authorTestDir = "xt"

func requireTestFolders(args language.GenerateArgs, rep common.Reporter) {
	for _, name := range common.TestFiles(args, TestKind, args.RegularFiles, func(name string) bool { return path.Ext(name) == testExt }) {
		file := path.Join(args.Rel, name)
		dirs := strings.Split(path.Dir(file), "/")
		if slices.Contains(dirs, testDir) || slices.Contains(dirs, authorTestDir) {
			continue
		}
		common.FailMisplacedTest(rep, languageName, args.Rel, file, testDir+"/ or "+authorTestDir+"/", common.FreeTarget(args.Config, file, testMove(file)))
	}
}

func testMove(file string) string {
	dirs := strings.Split(file, "/")
	if i := slices.Index(dirs, libDir); i >= 0 {
		return path.Join(path.Join(dirs[:i]...), testDir, path.Join(dirs[i+1:]...))
	}
	return path.Join(path.Dir(file), testDir, path.Base(file))
}
