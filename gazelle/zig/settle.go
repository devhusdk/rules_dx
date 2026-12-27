package zig

import (
	"path/filepath"
	"slices"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
)

type settledPackage struct {
	config  *config.Config
	passes  int
	removed []*rule.Rule
	refused bool
}

func settledOf(c *config.Config, rel string) settledPackage {
	return common.Cached(c, "zig_settled", rel, func() settledPackage { return settle(c, rel) })
}

func settle(c *config.Config, rel string) settledPackage {
	start := settledPackage{config: c}
	file := common.BuildFile(c, rel)
	if !rewrites(c, file) || !common.InRun(c, rel) {
		return start
	}
	files, err := listFiles(c, rel, ".")
	if err != nil {
		return settledPackage{config: c, refused: true}
	}
	args := language.GenerateArgs{Dir: filepath.Join(c.RepoRoot, filepath.FromSlash(rel)), Rel: rel, RegularFiles: files}
	settled := start
	text := ""
	if file != nil {
		text = string(file.Format())
	}
	seen := map[string]bool{text: true}
	for {
		args.Config, args.File = settled.config, common.BuildFile(settled.config, rel)
		next, removed, ok := rewrite(args)
		if !ok {
			settled.refused = true
			return settled
		}
		after := string(next.Format())
		if after == text {
			return settled
		}
		if seen[after] {
			return start
		}
		text, seen[after] = after, true
		settled = settledPackage{
			config:  common.WithBuildFile(c, next),
			passes:  settled.passes + 1,
			removed: slices.Concat(settled.removed, removed),
		}
	}
}

func rewrite(args language.GenerateArgs) (file *rule.File, removed []*rule.Rule, ok bool) {
	common.OriginalKinds(args, zigKinds)
	result, errs := common.MustAs[*zigLang](NewLanguage()).Finish(args, func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
		if !generates(args, rep) {
			return language.GenerateResult{}
		}
		_, result := generatePackage(args, kinds, rep)
		return result
	})
	if len(errs) > 0 {
		return nil, nil, false
	}
	if file = args.File; file == nil {
		file = rule.EmptyFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, zigKinds, nil)
	return file, result.Empty, true
}

func rewrites(c *config.Config, file *rule.File) bool {
	return (len(c.Langs) == 0 || slices.Contains(c.Langs, languageName)) &&
		(file == nil || !slices.ContainsFunc(file.Directives, func(d rule.Directive) bool { return d.Key == "ignore" }))
}

func generates(args language.GenerateArgs, rep common.Reporter) bool {
	return (slices.ContainsFunc(args.RegularFiles, isSupported) || args.File != nil && slices.ContainsFunc(args.File.Rules, func(r *rule.Rule) bool {
		_, ours := zigKinds[r.Kind()]
		return ours
	})) && !inParentModule(args, rep)
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if !generates(args, rep) {
		return language.GenerateResult{}
	}
	written := args.File
	settled := settledOf(args.Config, args.Rel)
	if settled.passes > 1 {
		args.Config, args.File = settled.config, common.BuildFile(settled.config, args.Rel)
		defer common.OriginalKinds(args, zigKinds)()
	}
	rules, result := generatePackage(args, kinds, rep)
	if rep.Failed() {
		return result
	}
	if settled.passes > 1 {
		for _, r := range settled.removed {
			again := func(other *rule.Rule) bool { return other.Kind() == r.Kind() && other.Name() == r.Name() }
			if common.ExistingRule(written, r.Kind(), r.Name()) != nil && !slices.ContainsFunc(slices.Concat(result.Gen, result.Empty), again) {
				result.Empty = append(result.Empty, r)
			}
		}
	}
	rules.noticeKept(result)
	return result
}
