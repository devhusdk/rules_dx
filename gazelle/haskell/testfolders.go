package haskell

import (
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

var sourceFolders = []string{"app", "lib", "src"}

func requireTestFolders(args language.GenerateArgs, owners *common.Owners, shared map[string]bool, compiled func(file string) bool, rep common.Reporter) {
	pkg := nearestPackage(args.Config, args.Rel)
	for _, name := range args.RegularFiles {
		file := path.Join(args.Rel, name)
		if !compiled(name) || !IsTestSource(name) || shared[name] || common.InTestFolder(path.Dir(file)) || pkg.testMain(file) {
			continue
		}
		owned := owners.Of(name)
		if len(owned) > 0 && !slices.ContainsFunc(owned, func(o common.Owner) bool { return o.Kind == TestKind }) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, name)
		if !ok {
			continue
		}
		if parsed := Parse(content); parsed.Main {
			common.FailMisplacedTest(rep, languageName, args.Rel, file, "test/ or tests/", common.FreeTarget(args.Config, file, testMove(file, ParseModule(content))))
		}
	}
}

func testMove(file, module string) string {
	root, inner := path.Dir(file), path.Base(file)
	if strings.Contains(module, ".") {
		nested := strings.ReplaceAll(module, ".", "/") + path.Ext(file)
		if above, ok := strings.CutSuffix("/"+file, "/"+nested); ok {
			root, inner = strings.TrimPrefix(above, "/"), nested
		}
	}
	if slices.Contains(sourceFolders, path.Base(root)) {
		root = path.Dir(root)
	}
	return path.Join(root, "test", inner)
}
