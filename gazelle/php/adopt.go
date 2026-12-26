package php

import (
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

func adoption(args language.GenerateArgs) common.Adoption {
	return common.Adoption{
		Kinds:  phpKinds,
		Judged: []string{"autoload_files"},
		Also: func(r *rule.Rule) []string {
			return common.LocalSources(args.File, r, "autoload_files")
		},
		Read: func(r *rule.Rule, files []common.SourceFile) common.SourceImports {
			return common.ReadNames(files, func(file common.SourceFile) (declares, imports []string, known bool) {
				declares, imports = Parse(file.Content)
				if r.Kind() == TestKind {
					imports = withoutPHPUnit(imports)
				}
				return declares, imports, isSupported(file.Name)
			})
		},
	}
}
