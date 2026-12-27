package zig

import (
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	buildScriptFile = "build.zig"
	buildScriptRule = "build_script"
)

func isScriptRule(r *rule.Rule) bool {
	return r.Kind() == LibraryKind && r.AttrString("main") == buildScriptFile
}

func addBuildScript(args language.GenerateArgs, rules writtenRules, result language.GenerateResult) language.GenerateResult {
	existing := common.ExistingRule(args.File, LibraryKind, buildScriptRule)
	listed := slices.ContainsFunc(rules.owners.Of(buildScriptFile), func(o common.Owner) bool {
		return o.Name != buildScriptRule
	})
	if !slices.Contains(args.RegularFiles, buildScriptFile) || listed {
		if existing != nil && isScriptRule(existing) {
			result.Empty = append(result.Empty, rule.NewRule(LibraryKind, buildScriptRule))
		}
		return result
	}
	r := rule.NewRule(LibraryKind, buildScriptRule)
	r.SetAttr("main", buildScriptFile)
	r.SetAttr("tags", []string{"no-typecheck"})
	result.Gen = append(result.Gen, r)
	result.Imports = append(result.Imports, common.WrapImportSet(nil))
	return result
}
