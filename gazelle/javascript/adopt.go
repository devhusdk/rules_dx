package javascript

import (
	"path"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs, known syncStateFiles, rep common.Reporter) common.Adoption {
	owners := common.FileOwners(args, javascriptKinds)
	return common.Adoption{
		Kinds: map[string]rule.KindInfo{
			libraryKind: javascriptKinds[libraryKind],
			testKind:    javascriptKinds[testKind],
			binaryKind:  javascriptKinds[binaryKind],
		},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			attr := "data"
			if r.Kind() == libraryKind {
				attr = "deps"
			}
			inLibrary := common.InSiblingLibrary(args, owners, r, attr, libraryKind)
			out := naming.ReadWritten(args, files, func(file string, refs []common.ImportRef) bool {
				extends, err := known.extended(args.Config, path.Join(args.Rel, file), refs)
				if err != nil {
					rep.Fail(common.InPackage(args.Rel), "javascript: %s: %s: %v", args.Rel, file, err)
				}
				return extends || inLibrary(file)
			})
			// Why: data also holds what a program reads when it runs, and no import names that.
			out.Partial = out.Partial || attr == "data"
			return out
		},
	}
}
