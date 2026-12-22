package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var outputlessKinds = []string{"alias", "config_setting", "exports_files", "filegroup", "licenses", "package", "package_group", "test_suite"}

func MayBeOutput(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(name string) bool {
	known := make(map[string]bool)
	undeclared := false
	if args.File != nil {
		undeclared = slices.ContainsFunc(args.File.File.Stmt, func(stmt build.Expr) bool {
			_, ok := stmt.(*build.Comprehension)
			return ok
		})
		for _, r := range args.File.Rules {
			outs := r.AttrStrings("outs")
			if out := r.AttrString("out"); out != "" {
				outs = append(outs, out)
			}
			for _, name := range append(outs, r.Name()) {
				known[name] = true
			}
			_, own := kinds[r.Kind()]
			if len(outs) == 0 && !own && !slices.Contains(outputlessKinds, r.Kind()) {
				undeclared = true
			}
		}
	}
	return func(name string) bool {
		return !IsFile(args.Config, path.Join(args.Rel, name)) && (undeclared || known[name])
	}
}
