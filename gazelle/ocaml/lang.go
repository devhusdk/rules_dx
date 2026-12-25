package ocaml

import (
	"path"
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

const (
	languageName = "ocaml"
	ModuleKind   = "ocaml_module"
	TestKind     = "ocaml_test"
	sourceExt    = ".ml"
	testSuffix   = "_test" + sourceExt
)

var executableKinds = []string{"ocaml_bench", "ocaml_binary", "ocaml_fuzz_test", TestKind}

var ocamlKinds = map[string]rule.KindInfo{
	ModuleKind: {
		MatchAttrs:     []string{"src"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"sig": true, "src": true},
	},
	TestKind: {
		MatchAttrs:     []string{"main"},
		NonEmptyAttrs:  map[string]bool{"main": true},
		MergeableAttrs: map[string]bool{"main": true, "sig": true},
	},
}

type ocamlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &ocamlLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName: languageName,
		LibraryKind:  ModuleKind,
		ExtraKinds:   []string{TestKind},
		Kinds:        ocamlKinds,
		DefsPackage:  "ocaml:defs.bzl",
		ImportAttr:   "src",
		Generate:     generateRules,
	})}
}

func (l *ocamlLang) Imports(*config.Config, *rule.Rule, *rule.File) []resolve.ImportSpec {
	return nil
}

func (l *ocamlLang) Resolve(*config.Config, *resolve.RuleIndex, *repo.RemoteCache, *rule.Rule, any, label.Label) {
}

func isTestSource(file string) bool { return strings.HasSuffix(file, testSuffix) }

func generatedRule(args language.GenerateArgs, file string) *rule.Rule {
	name := strings.TrimSuffix(file, sourceExt)
	if !isTestSource(file) {
		r := rule.NewRule(ModuleKind, name)
		r.SetAttr("src", file)
		return r
	}
	r := rule.NewRule(TestKind, name)
	if existing := common.ExistingRule(args.File, TestKind, name); existing == nil || existing.Attr("main") != nil {
		r.SetAttr("main", file)
	}
	common.SizeSmall(r)
	return r
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	present := make(map[string]bool, len(args.RegularFiles))
	var impls []string
	for _, f := range args.RegularFiles {
		present[f] = true
		if strings.HasSuffix(f, sourceExt) && !sourceClaimed(args, f) {
			impls = append(impls, f)
		}
	}
	sort.Strings(impls)
	var result language.GenerateResult
	var claimants []common.Claimant
	for _, f := range impls {
		r := generatedRule(args, f)
		if sig := f + "i"; present[sig] {
			r.SetAttr("sig", sig)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, nil)
		claimants = append(claimants, common.Claimant{Name: r.Name(), Source: path.Join(args.Rel, f), Kind: r.Kind()})
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "ocaml: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	outs := common.RuleOutputs(existingRules(args)...)
	owns := func(r *rule.Rule) bool {
		return !slices.ContainsFunc(entrySources(args, r), func(src string) bool {
			return strings.ContainsAny(src, ":/@") || present[src] || outs[src]
		})
	}
	return common.MergeStaleOwned(args, result, kinds, owns)
}

func entrySources(args language.GenerateArgs, r *rule.Rule) []string {
	attr := "main"
	if r.Kind() == ModuleKind {
		attr = "src"
	} else if r.Attr(attr) == nil && slices.Contains(executableKinds, r.Kind()) {
		return []string{path.Base(r.Name()) + sourceExt}
	}
	return common.ExprSources(args.File, r.Attr(attr))
}

func regenerates(r *rule.Rule, file string) bool {
	if isTestSource(file) {
		return r.Kind() == TestKind && r.Name() == strings.TrimSuffix(file, sourceExt)
	}
	return r.Kind() == ModuleKind
}

func sourceClaimed(args language.GenerateArgs, file string) bool {
	return slices.ContainsFunc(existingRules(args), func(r *rule.Rule) bool {
		if regenerates(r, file) {
			return false
		}
		sources := append(entrySources(args, r), common.ExprSources(args.File, r.Attr("srcs"))...)
		return slices.ContainsFunc(sources, func(src string) bool {
			name, local := common.LocalSource(args.Rel, src)
			return local && name == file
		})
	})
}

func existingRules(args language.GenerateArgs) []*rule.Rule {
	var rules []*rule.Rule
	if args.File != nil {
		rules = append(rules, args.File.Rules...)
	}
	return append(rules, args.OtherGen...)
}

func init() { common.RegisterLanguage(NewLanguage) }
