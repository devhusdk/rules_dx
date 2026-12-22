package common

import (
	"path"
	"slices"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var outputlessKinds = []string{"alias", "config_setting", "filegroup", "package_group", "test_suite"}

func MayBeOutput(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(name string) bool {
	known := make(map[string]bool)
	undeclared := false
	if args.File != nil {
		for _, r := range args.File.Rules {
			outs := r.AttrStrings("outs")
			if out := r.AttrString("out"); out != "" {
				outs = append(outs, out)
			}
			for _, name := range append(outs, r.Name()) {
				known[name] = true
			}
			_, own := kinds[r.Kind()]
			if r.Name() != "" && !own && len(outs) == 0 && !slices.Contains(outputlessKinds, r.Kind()) {
				undeclared = true
			}
		}
	}
	return func(name string) bool {
		return !IsFile(args.Config, path.Join(args.Rel, name)) && (undeclared || known[name])
	}
}
