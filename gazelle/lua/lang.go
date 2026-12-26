package lua

import (
	"path"
	"slices"
	"sort"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "lua"

var luaKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind: {
		MatchAttrs:    []string{"main"},
		NonEmptyAttrs: map[string]bool{"main": true},
		MergeableAttrs: map[string]bool{
			"deps": true,
			"main": true,
			"srcs": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
}

type luaLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &luaLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          luaKinds,
		DefsPackage:    "lua:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		External:       "luarocks",
		UnresolvedHint: "add a local one-source library or an exact # gazelle:resolve mapping",
		Generate:       generateRules,
	})}
}

func (l *luaLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind {
		return nil
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if name, ok := ModuleName(pkg, src, r.AttrString("strip_import_prefix"), r.AttrString("import_prefix")); ok {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: name})
		}
	}
	return specs
}

const benchKind = "lua_bench"

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func mainOf(f *rule.File, r *rule.Rule, files []string) string {
	if main := r.AttrString("main"); main != "" {
		name, _ := common.LocalSource(f.Pkg, main)
		return name
	}
	srcs := common.LocalSources(f, r, "srcs")
	named := path.Base(r.Name()) + sourceExt
	if len(srcs) != 1 || slices.Contains(files, named) {
		return named
	}
	return srcs[0]
}

func isBinary(kind string) bool { return kind == BinaryKind || kind == benchKind }

func claimedByBinary(owners *common.Owners, f *rule.File, files []string) map[string]bool {
	claimed := owners.Where(func(o common.Owner) bool { return o.Ours() && isBinary(o.Kind) })
	if f == nil {
		return claimed
	}
	for _, r := range f.Rules {
		if isBinary(r.Kind()) && r.Attr("main") == nil {
			claimed[mainOf(f, r, files)] = true
		}
	}
	return claimed
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	handwritten := handwrittenTests(args.File, args.RegularFiles)
	owners := common.FileOwners(args, kinds)
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language: languageName,
		Sources: func() ([]string, []string, error) {
			srcs, tests := packageSources(args, owners)
			return srcs, owners.WithoutHidden(tests, TestKind, TestTargetName), nil
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			var planned []common.PlannedRule
			for _, split := range common.LibrarySplits(args, kinds, LibraryKind, libName, srcs) {
				planned = append(planned, common.PlanSources(LibraryKind, split.Name, args.Rel, split.Srcs, ParseImports))
			}
			for _, src := range args.RegularFiles {
				if existing := handwritten[src]; len(existing) > 1 && isSupported(src) && IsTestSource(src) {
					for _, r := range existing[1:] {
						planned = append(planned, handwrittenTest(r, src))
					}
				}
			}
			return planned
		},
		Test: func(src string) (common.PlannedRule, error) {
			if existing := handwritten[src]; len(existing) > 0 {
				return handwrittenTest(existing[0], src), nil
			}
			test, err := common.PlanTest(TestKind, src, TestTargetName, ParseImports)
			if err != nil {
				return common.PlannedRule{}, err
			}
			test.Rule.SetAttr("main", src)
			return test, nil
		},
	})
}

func packageSources(args language.GenerateArgs, owners *common.Owners) (srcs, tests []string) {
	binary := claimedByBinary(owners, args.File, args.RegularFiles)
	for _, name := range args.RegularFiles {
		switch {
		case !isSupported(name):
		case IsTestSource(name):
			tests = append(tests, name)
		case binary[name]:
		default:
			if _, ok := ModuleName(args.Rel, name, "", ""); ok {
				srcs = append(srcs, name)
			}
		}
	}
	sort.Strings(srcs)
	sort.Strings(tests)
	return srcs, tests
}

func handwrittenTest(existing *rule.Rule, src string) common.PlannedRule {
	r := rule.NewRule(TestKind, existing.Name())
	if existing.Attr("main") != nil {
		r.SetAttr("main", src)
	}
	if listed := existing.AttrStrings("srcs"); len(listed) > 0 {
		r.SetAttr("srcs", listed)
	}
	return common.PlannedRule{Rule: r, Handwritten: true, Reads: []string{src}, Parse: ParseImports}
}

func handwrittenTests(f *rule.File, files []string) map[string][]*rule.Rule {
	byMain := make(map[string][]*rule.Rule)
	if f == nil {
		return byMain
	}
	for _, r := range f.Rules {
		if r.Kind() != TestKind {
			continue
		}
		main := mainOf(f, r, files)
		byMain[main] = append(byMain[main], r)
	}
	return byMain
}

func init() { common.RegisterLanguage(NewLanguage) }
