package ocaml

import (
	"maps"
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
	"github.com/bazelbuild/buildtools/build"
)

const (
	languageName = "ocaml"
	ModuleKind   = "ocaml_module"
	TestKind     = "ocaml_test"
	sourceExt    = ".ml"
	interfaceExt = ".mli"

	signatureKind  = "ocaml_signature"
	testSuffix     = "_test" + sourceExt
	writtenDepsKey = "ocaml_written_deps"
)

var executableKinds = []string{"ocaml_bench", "ocaml_binary", "ocaml_fuzz_test", TestKind}

var ocamlKinds = map[string]rule.KindInfo{
	ModuleKind: kindInfo("src"),
	TestKind:   kindInfo("main"),
}

func kindInfo(source string) rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{source},
		NonEmptyAttrs:  map[string]bool{source: true},
		MergeableAttrs: map[string]bool{"sig": true, source: true},
		ResolveAttrs:   map[string]bool{"deps": true},
	}
}

type ocamlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &ocamlLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    ModuleKind,
		ExtraKinds:     []string{TestKind},
		Kinds:          ocamlKinds,
		DefsPackage:    "ocaml:defs.bzl",
		ImportAttr:     "src",
		IsStdLib:       IsStdLib,
		WellKnown:      toolchainLibraries,
		Lookups:        func(pkg, module string) []string { return []string{packageModule(pkg, module), module} },
		UnresolvedHint: "add an ocaml_module for that module or a # gazelle:resolve ocaml mapping on it, for example # gazelle:resolve ocaml Cmdliner @opam//cmdliner",
		Generate:       generateRules,
	})}
}

func ModuleName(stem string) string {
	if stem == "" {
		return ""
	}
	return strings.ToUpper(stem[:1]) + stem[1:]
}

func packageModule(pkg, module string) string { return "//" + pkg + ":" + module }

func compiledModule(r *rule.Rule, f *rule.File) string {
	if name := r.AttrString("module_name"); name != "" {
		return ModuleName(name)
	}
	sig, local := common.LocalSource(f.Pkg, r.AttrString("sig"))
	if !local || strings.HasSuffix(sig, interfaceExt) {
		return ModuleName(r.Name())
	}
	for _, other := range f.Rules {
		if other.Kind() != signatureKind || other.Name() != sig {
			continue
		}
		if name := other.AttrString("module_name"); name != "" {
			return ModuleName(name)
		}
		return ModuleName(strings.TrimSuffix(path.Base(strings.ReplaceAll(other.AttrString("src"), ":", "/")), interfaceExt))
	}
	return ModuleName(r.Name())
}

func (l *ocamlLang) Imports(_ *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != ModuleKind {
		return nil
	}
	module := compiledModule(r, f)
	return []resolve.ImportSpec{
		{Lang: languageName, Imp: module},
		{Lang: languageName, Imp: packageModule(f.Pkg, module)},
	}
}

func (l *ocamlLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	spec.IsStdLib = func(module string) bool {
		sibling := resolve.ImportSpec{Lang: languageName, Imp: packageModule(from.Pkg, module)}
		return IsStdLib(module) && !slices.ContainsFunc(ix.FindRulesByImportWithConfig(c, sibling, languageName), func(m resolve.FindResult) bool { return m.Label != from })
	}
	guessed := make(map[string]bool)
	if refs, ok := common.UnwrapRefImportSet(raw); ok {
		refs = slices.Clone(refs)
		for i, ref := range refs {
			guessed[ref.Root] = ref.Optional
			refs[i].Optional = false
		}
		raw = common.WrapRefImportSet(refs)
	}
	unknown := false
	spec.Optional = func(module string) bool {
		unknown = unknown || guessed[module]
		return guessed[module]
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
	file, written := r.PrivateAttr(writtenDepsKey).(*rule.File)
	if !unknown || !written {
		return
	}
	generated := r.Attr("deps")
	if generated == nil {
		generated = &build.ListExpr{}
	}
	r.SetAttr("deps", common.KeepListed(from, file, "deps", generated))
}

func moduleRefs(args language.GenerateArgs, impl string, sig bool) ([]common.ImportRef, string, error) {
	content, err := common.ReadOptional(filepath.Join(args.Dir, impl))
	if err != nil {
		return nil, impl, err
	}
	refs := ParseImplementation(content)
	if !sig {
		return refs, "", nil
	}
	if content, err = common.ReadOptional(filepath.Join(args.Dir, impl+"i")); err != nil {
		return nil, impl + "i", err
	}
	return mergeRefs(refs, ParseInterface(content)), "", nil
}

func mergeRefs(a, b []common.ImportRef) []common.ImportRef {
	merged := make(map[string]common.ImportRef, len(a)+len(b))
	for _, ref := range slices.Concat(a, b) {
		if known, ok := merged[ref.Root]; ok {
			ref.Optional = ref.Optional && known.Optional
		}
		merged[ref.Root] = ref
	}
	return slices.SortedFunc(maps.Values(merged), func(x, y common.ImportRef) int { return strings.Compare(x.Root, y.Root) })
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
		if old := existingFor(args, f); old != nil {
			if sig := old.AttrString("sig"); sig != "" && !strings.HasSuffix(sig, interfaceExt) {
				r.SetAttr("sig", sig)
			}
			if old.Attr("deps") != nil {
				r.SetPrivateAttr(writtenDepsKey, args.File)
			}
		}
		result.Gen = append(result.Gen, r)
		refs, file, err := moduleRefs(args, f, present[f+"i"])
		if err != nil {
			common.FailRead(rep.Fail, languageName, args.Rel, file, err)
		}
		result.Imports = append(result.Imports, common.WrapRefImportSet(refs))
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

func existingFor(args language.GenerateArgs, file string) *rule.Rule {
	if args.File == nil {
		return nil
	}
	for _, r := range args.File.Rules {
		if !regenerates(r, file) {
			continue
		}
		if slices.ContainsFunc(entrySources(args, r), func(src string) bool {
			name, local := common.LocalSource(args.Rel, src)
			return local && name == file
		}) {
			return r
		}
	}
	return nil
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
