package php

import (
	"context"
	"os"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const languageName = "php"

const runfilesClass = `Bazel\Runfiles\Runfiles`

var runfilesLabel = label.New("rules_dx", "php", "runfiles")

var phpKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind:    common.LibraryKindInfo(),
}

type phpLang struct {
	*common.SingleLang
	excludes []string
}

func NewLanguage() language.Language {
	l := &phpLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          phpKinds,
		DefsPackage:    "php:defs.bzl",
		ImportAttr:     "srcs",
		External:       "composer",
		IsImportSource: isSupported,
		IsStdLib:       IsStdLib,
		QualifiedIDs:   qualifiedIDs,
		UnresolvedHint: "add a local php_library that declares the class, or a # gazelle:resolve / resolve_regexp mapping",
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return generateRules(args, kinds, rep, l.excludes)
		},
		ConfigureExt: func(_ *config.Config, rel string, f *rule.File, _ common.Reporter) {
			l.excludes = common.AppendExcludes(l.excludes, rel, f)
		},
	})
	return l
}

func (l *phpLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw interface{}, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == runfilesClass {
			return []label.Label{runfilesLabel}, ""
		}
		if external == nil {
			return nil, ""
		}
		return external(name)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func (l *phpLang) Before(ctx context.Context) {
	l.excludes = nil
	l.SingleLang.Before(ctx)
}

func qualifiedIDs(file string) []string {
	content, err := common.ReadSource(file)
	if err != nil {
		return nil
	}
	declares, _ := Parse(content)
	return declares
}

func (l *phpLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() != LibraryKind || f == nil {
		return specs
	}
	seen := make(map[string]bool, len(specs))
	for _, s := range specs {
		seen[s.Imp] = true
	}
	for _, src := range r.AttrStrings("autoload_files") {
		if !isSupported(src) {
			continue
		}
		for _, id := range qualifiedIDs(filepath.Join(filepath.Dir(f.Path), src)) {
			if !seen[id] {
				seen[id] = true
				specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: id})
			}
		}
	}
	return specs
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter, excludes []string) language.GenerateResult {
	if common.OwnedByAncestor(args.Config, args.Rel, treeDirs...) {
		return language.GenerateResult{}
	}
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel, Excludes: excludes}
	autoload := autoloadFiles(args)
	srcs, err := librarySources(args, tree, autoload, handwrittenSources(args))
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	tests, err := testSources(args, tree)
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	if len(srcs) == 0 && len(tests) == 0 {
		return common.MergeStaleOwned(args.File, language.GenerateResult{}, kinds, ownsStale(args, ""))
	}
	libName, err := common.PackageTargetName(args)
	if args.Rel != "" {
		libName, err = DirTargetName(args.Rel)
	}
	if err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	splits, srcs := librarySplits(args, libName, srcs)
	var claimants []common.Claimant
	for _, split := range splits {
		claimants = append(claimants, common.Claimant{Name: split.name, Source: args.Rel, Kind: LibraryKind})
	}
	if len(srcs) > 0 {
		claimants = append(claimants, common.Claimant{Name: libName, Source: args.Rel, Kind: LibraryKind})
	}
	testNames := make(map[string]string, len(tests))
	byName := make(map[string]string, len(tests))
	for _, src := range tests {
		name, err := TestTargetName(src)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
			return language.GenerateResult{}
		}
		if other, dup := byName[name]; dup {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: tests %s and %s both name the target %q", languageName, args.Rel, other, src, name)
			return language.GenerateResult{}
		}
		byName[name] = src
		testNames[src] = name
		claimants = append(claimants, common.Claimant{Name: name, Source: src, Kind: TestKind})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
		return language.GenerateResult{}
	}
	var result language.GenerateResult
	add := func(kind, name string, files, extra []string) {
		r := rule.NewRule(kind, name)
		parse := parseImports
		if kind == TestKind {
			common.SizeSmall(r)
			parse = parseTestImports
		}
		r.SetAttr("srcs", files)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapImportSet(common.ReadImports(args, languageName, slices.Concat(files, extra), parse, rep)))
	}
	for _, split := range splits {
		add(LibraryKind, split.name, split.srcs, autoload[split.name])
	}
	if len(srcs) > 0 {
		add(LibraryKind, libName, srcs, autoload[libName])
	}
	for _, src := range tests {
		add(TestKind, testNames[src], []string{src}, nil)
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return common.MergeStaleOwned(args.File, result, kinds, ownsStale(args, libName))
}

type librarySplit struct {
	name string
	srcs []string
}

func librarySplits(args language.GenerateArgs, libName string, candidates []string) ([]librarySplit, []string) {
	if args.File == nil {
		return nil, candidates
	}
	free := make(map[string]bool, len(candidates))
	for _, src := range candidates {
		free[src] = true
	}
	var splits []librarySplit
	for _, r := range args.File.Rules {
		if r.Kind() != LibraryKind || r.Name() == libName {
			continue
		}
		listed := r.AttrStrings("srcs")
		if len(listed) == 0 {
			continue
		}
		srcs := make([]string, 0, len(listed))
		seen := make(map[string]bool, len(listed))
		taken := true
		for _, src := range listed {
			src = path.Clean(src)
			if !free[src] {
				taken = false
				break
			}
			if !seen[src] {
				seen[src] = true
				srcs = append(srcs, src)
			}
		}
		if !taken {
			continue
		}
		for _, src := range srcs {
			delete(free, src)
		}
		sort.Strings(srcs)
		splits = append(splits, librarySplit{name: r.Name(), srcs: srcs})
	}
	rest := make([]string, 0, len(free))
	for _, src := range candidates {
		if free[src] {
			rest = append(rest, src)
		}
	}
	return splits, rest
}

func autoloadFiles(args language.GenerateArgs) map[string][]string {
	out := make(map[string][]string)
	if args.File == nil {
		return out
	}
	for _, r := range args.File.Rules {
		if r.Kind() == LibraryKind {
			if files := r.AttrStrings("autoload_files"); len(files) > 0 {
				out[r.Name()] = files
			}
		}
	}
	return out
}

func handwrittenSources(args language.GenerateArgs) map[string]bool {
	out := make(map[string]bool)
	if args.File == nil {
		return out
	}
	for _, r := range args.File.Rules {
		if r.Kind() == LibraryKind || r.Kind() == TestKind {
			continue
		}
		for _, src := range r.AttrStrings("srcs") {
			out[path.Clean(src)] = true
		}
	}
	return out
}

func ownsStale(args language.GenerateArgs, libName string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if r.Name() == libName {
			return true
		}
		if len(r.AttrStrings("srcs")) == 0 {
			return false
		}
		for _, src := range r.AttrStrings("srcs") {
			if strings.ContainsAny(src, ":@") {
				return false
			}
			if _, err := os.Stat(filepath.Join(args.Dir, filepath.FromSlash(src))); err == nil {
				return false
			}
		}
		return true
	}
}

func parseImports(content []byte) []string {
	_, names := Parse(content)
	return names
}

func parseTestImports(content []byte) []string {
	return slices.DeleteFunc(parseImports(content), func(name string) bool { return strings.HasPrefix(name, `PHPUnit\`) })
}

func librarySources(args language.GenerateArgs, tree common.SourceTree, autoload map[string][]string, handwritten map[string]bool) ([]string, error) {
	skip := make(map[string]bool)
	for f := range handwritten {
		skip[f] = true
	}
	for _, files := range autoload {
		for _, f := range files {
			skip[path.Clean(f)] = true
		}
	}
	keep := func(name string) bool {
		return isSupported(name) && !isTestSource(path.Base(name)) && !skip[name]
	}
	srcs, err := tree.Tree(srcDir, keep)
	if err != nil {
		return nil, err
	}
	for _, name := range args.RegularFiles {
		if keep(name) && !tree.Excluded(name) {
			srcs = append(srcs, name)
		}
	}
	sort.Strings(srcs)
	return srcs, nil
}

func testSources(args language.GenerateArgs, tree common.SourceTree) ([]string, error) {
	keep := func(name string) bool { return isSupported(name) && isTestSource(path.Base(name)) }
	var tests []string
	for _, name := range args.RegularFiles {
		if keep(name) && !tree.Excluded(name) {
			tests = append(tests, name)
		}
	}
	for _, dir := range testDirs {
		found, err := tree.Tree(dir, keep)
		if err != nil {
			return nil, err
		}
		tests = append(tests, found...)
	}
	sort.Strings(tests)
	return tests, nil
}

var dirFS = os.DirFS

func init() { common.RegisterLanguage(NewLanguage) }
