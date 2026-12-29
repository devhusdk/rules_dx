package ocaml

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/ocaml/syntax"

	"github.com/bazelbuild/bazel-gazelle/language"
)

var sourceFolders = []string{"bin", "lib", "src"}

func requireTestFolders(args language.GenerateArgs, owners *common.Owners, dune *dunePackage, impls []string, claimed func(file string) bool, rep common.Reporter) {
	files := slices.Concat(args.RegularFiles, impls)
	slices.Sort(files)
	for _, name := range slices.Compact(files) {
		file := path.Join(args.Rel, name)
		if !isTestSource(name) || common.InTestFolder(path.Dir(file)) || dune.declaresTest(strings.TrimSuffix(name, sourceExt)) {
			continue
		}
		unclaimed := slices.Contains(impls, name) && !claimed(name)
		if written(owners, fileSource(name), TestKind) || unclaimed && kindOf(args, owners, dune, fileSource(name), rep) == TestKind {
			moved := common.FreeTarget(args.Config, file, testMove(file))
			common.FailMisplacedTest(rep, languageName, args.Rel, file, "test/ or tests/", moved, interfaceMove(args, file, moved)...)
		}
	}
}

func (d *dunePackage) declaresTest(stem string) bool {
	return d != nil && d.programs[syntax.ModuleName(stem)] == TestKind
}

func interfaceMove(args language.GenerateArgs, file, moved string) []string {
	signature := strings.TrimSuffix(file, sourceExt) + interfaceExt
	if !slices.Contains(args.RegularFiles, path.Base(signature)) {
		return nil
	}
	return []string{"git mv " + signature + " " + strings.TrimSuffix(moved, sourceExt) + interfaceExt}
}

func testMove(file string) string {
	root := path.Dir(file)
	if slices.Contains(sourceFolders, path.Base(root)) {
		root = path.Dir(root)
	}
	return path.Join(root, "test", path.Base(file))
}
