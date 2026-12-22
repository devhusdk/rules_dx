package common

import (
	"path"
	"slices"
	"strings"
	"sync"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/buildtools/build"
)

var outputlessKinds = []string{"alias", "config_setting", "exports_files", "filegroup", "licenses", "package", "package_group", "sh_library", "test_suite"}

func declaresOutputs(kind string) bool {
	return slices.Contains(outputlessKinds, kind) || strings.HasSuffix(kind, "_binary") || strings.HasSuffix(kind, "_test")
}

var registeredKinds = sync.OnceValue(func() map[string]bool {
	kinds := make(map[string]bool)
	for _, lang := range RegisteredLanguages() {
		for kind := range lang.Kinds() {
			kinds[kind] = true
		}
	}
	return kinds
})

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
			if len(outs) == 0 && !own && !registeredKinds()[r.Kind()] && !declaresOutputs(r.Kind()) {
				undeclared = true
			}
		}
	}
	return func(name string) bool {
		return (undeclared || known[name]) && !IsFile(args.Config, path.Join(args.Rel, name))
	}
}
