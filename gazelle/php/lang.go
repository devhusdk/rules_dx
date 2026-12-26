package php

import (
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

var phpKinds = map[string]rule.KindInfo{
	LibraryKind: common.LibraryKindInfo(),
	TestKind:    common.LibraryKindInfo(),
}

type phpLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &phpLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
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
		Generate:       generateRules,
	})}
}

func (l *phpLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if name == runfilesClass {
			return []label.Label{common.RulesDxLabel(c, "php", "runfiles")}, ""
		}
		if external == nil {
			return nil, ""
		}
		return external(name)
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
}

func qualifiedIDs(file string) ([]string, error) {
	content, err := common.ReadOptional(file)
	declares, _ := Parse(content)
	return declares, err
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
	for _, src := range common.LocalSources(f, r, "autoload_files") {
		if !isSupported(src) {
			continue
		}
		ids, err := qualifiedIDs(filepath.Join(filepath.Dir(f.Path), src))
		if err != nil {
			l.FailRead(f.Pkg, src, err)
		}
		for _, id := range ids {
			if !seen[id] {
				seen[id] = true
				specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: id})
			}
		}
	}
	return specs
}

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	if common.OwnedByAncestor(args.Config, args.Rel, treeDirs...) {
		return language.GenerateResult{}
	}
	tree := common.SourceTree{FS: dirFS(args.Dir), Config: args.Config, Rel: args.Rel}
	autoload := autoloadFiles(args)
	return common.GeneratePackage(args, kinds, rep, common.PackagePlan{
		Language: languageName,
		Sources: func() ([]string, []string, error) {
			srcs, err := librarySources(args, tree, autoload, handwrittenSources(args, kinds))
			if err != nil {
				return nil, nil, err
			}
			tests, err := testSources(args, tree)
			return srcs, common.FileOwners(args, kinds).WithoutHidden(tests, TestKind, TestTargetName), err
		},
		Libraries: func(libName string, srcs []string) []common.PlannedRule {
			splits := common.LibrarySplits(args, kinds, LibraryKind, libName, srcs)
			libraries := make([]common.PlannedRule, 0, len(splits))
			for _, split := range splits {
				library := common.PlanSources(LibraryKind, split.Name, args.Rel, split.Srcs, parseImports)
				library.Reads = slices.Concat(split.Srcs, autoload[split.Name])
				libraries = append(libraries, library)
			}
			return libraries
		},
		Test: func(src string) (common.PlannedRule, error) {
			return common.PlanTest(TestKind, src, TestTargetName, parseTestImports)
		},
	})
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

func handwrittenSources(args language.GenerateArgs, kinds map[string]rule.KindInfo) map[string]bool {
	return common.FileOwners(args, kinds).Where(func(o common.Owner) bool {
		return o.Ours() && o.Attr == "srcs" && strings.HasPrefix(o.Kind, "php_") && o.Kind != LibraryKind && o.Kind != TestKind
	})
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
		if keep(name) {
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
		if keep(name) {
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
