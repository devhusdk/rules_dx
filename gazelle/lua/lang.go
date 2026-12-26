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
	return l.Indexed(r, f, specs)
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

func claimedByProgram(owners *common.Owners, f *rule.File, files []string) map[string]bool {
	claimed := owners.Where(func(o common.Owner) bool { return o.Ours() && isBinary(o.Kind) })
	if f == nil {
		return claimed
	}
	for _, r := range f.Rules {
		if (isBinary(r.Kind()) || r.Kind() == TestKind) && r.Attr("main") == nil {
			claimed[mainOf(f, r, files)] = true
		}
	}
	return claimed
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args))
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language:    languageName,
		Sources: func() ([]string, []string, error) {
			srcs, tests := packageSources(args, common.FileOwners(args, kinds))
			return srcs, tests, nil
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			left := common.FileOwners(args, kinds).Left(srcs, LibraryKind, libName)
			if len(left) == 0 {
				return nil
			}
			return []common.PlannedRule{common.PlanSources(LibraryKind, libName, args.Rel, left, ParseImports)}
		},
		Test: func(src string) (common.PlannedRule, error) {
			test, err := common.PlanTest(TestKind, src, TestTargetName, ParseImports)
			if err != nil {
				return common.PlannedRule{}, err
			}
			test.Rule.SetAttr("main", src)
			if written := common.ExistingRule(args.File, TestKind, test.Rule.Name()); written != nil {
				for _, attr := range []string{"main", "srcs"} {
					if written.Attr(attr) == nil {
						test.Rule.DelAttr(attr)
					}
				}
			}
			return test, nil
		},
	})
}

func packageSources(args language.GenerateArgs, owners *common.Owners) (srcs, tests []string) {
	binary := claimedByProgram(owners, args.File, args.RegularFiles)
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

func init() { common.RegisterLanguage(NewLanguage) }
