package lua

import (
	"path"
	"slices"
	"sort"
	"strings"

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
		return strings.TrimPrefix(main, ":")
	}
	srcs := common.LocalSources(f, r, "srcs")
	named := path.Base(r.Name()) + sourceExt
	if len(srcs) != 1 || slices.Contains(files, named) {
		return named
	}
	return srcs[0]
}

func claimedByBinary(f *rule.File, files []string) map[string]bool {
	claimed := make(map[string]bool)
	if f == nil {
		return claimed
	}
	for _, r := range f.Rules {
		if r.Kind() != BinaryKind && r.Kind() != benchKind {
			continue
		}
		claimed[mainOf(f, r, files)] = true
		for _, src := range common.LocalSources(f, r, "srcs") {
			claimed[src] = true
		}
	}
	return claimed
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	binary := claimedByBinary(args.File, args.RegularFiles)
	var srcs, tests []string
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
	if len(srcs) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args, language.GenerateResult{}, kinds, common.OwnsByName(args, ""))
	}
	libName, err := common.PackageTargetName(args)
	if args.Rel != "" {
		libName, err = DirTargetName(args.Rel)
	}
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	var claimants []common.Claimant
	if len(srcs) > 0 {
		claimants = append(claimants, common.Claimant{Name: libName, Source: args.Rel, Kind: LibraryKind})
	}
	handwritten := handwrittenTests(args.File, args.RegularFiles)
	testNames := make(map[string]string, len(tests))
	for _, src := range tests {
		if r := handwritten[src]; r != nil {
			testNames[src] = r.Name()
			continue
		}
		name, testErr := TestTargetName(src)
		if testErr != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, testErr)
			return language.GenerateResult{}
		}
		testNames[src] = name
		claimants = append(claimants, common.Claimant{Name: name, Source: src, Kind: TestKind})
	}
	if checkErr := common.CheckClaims(args.File, args.OtherGen, claimants); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, checkErr)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	if len(srcs) > 0 {
		r := rule.NewRule(LibraryKind, libName)
		r.SetAttr("srcs", srcs)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(common.ReadImports(args, languageName, srcs, ParseImports, rep)))
	}
	for _, src := range tests {
		r := rule.NewRule(TestKind, testNames[src])
		if existing := handwritten[src]; existing == nil {
			common.SizeSmall(r)
			r.SetAttr("main", src)
			r.SetAttr("srcs", []string{src})
		} else {
			if existing.Attr("main") != nil {
				r.SetAttr("main", src)
			}
			if listed := existing.AttrStrings("srcs"); len(listed) > 0 {
				r.SetAttr("srcs", listed)
			}
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(common.ReadImports(args, languageName, []string{src}, ParseImports, rep)))
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return common.MergeStaleOwned(args, result, kinds, common.OwnsByName(args, libName))
}

func handwrittenTests(f *rule.File, files []string) map[string]*rule.Rule {
	byMain := make(map[string]*rule.Rule)
	if f == nil {
		return byMain
	}
	for _, r := range f.Rules {
		if r.Kind() != TestKind {
			continue
		}
		main := mainOf(f, r, files)
		if byMain[main] == nil {
			byMain[main] = r
		}
	}
	return byMain
}

func init() { common.RegisterLanguage(NewLanguage) }
