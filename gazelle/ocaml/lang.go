package ocaml

import (
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"sync"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/ocaml/syntax"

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
	ecosystem    = "opam"
	ModuleKind   = "ocaml_module"
	BinaryKind   = "ocaml_binary"
	TestKind     = "ocaml_test"
	sourceExt    = ".ml"
	interfaceExt = ".mli"
	programFile  = "main.ml"

	signatureKind = "ocaml_signature"
	libraryKind   = "ocaml_library"
	libraryAttr   = "library"
	testSuffix    = "_test"
	clashSuffix   = "_ocaml"
	writtenKey    = "ocaml_written"
)

var executableKinds = []string{"ocaml_bench", BinaryKind, "ocaml_fuzz_test", TestKind}

var ocamlKinds = map[string]rule.KindInfo{
	ModuleKind:    moduleInfo(),
	BinaryKind:    kindInfo("main"),
	TestKind:      kindInfo("main"),
	signatureKind: {},
	lexKind: {
		MatchAttrs:     []string{"src"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true, "out": true},
	},
	libraryKind: {
		NonEmptyAttrs:  map[string]bool{"manifest": true},
		MergeableAttrs: map[string]bool{"manifest": true, "module_name": true},
	},
	ppxKind: {
		NonEmptyAttrs:  map[string]bool{librariesAttr: true},
		MergeableAttrs: map[string]bool{librariesAttr: true},
		ResolveAttrs:   map[string]bool{"deps": true},
	},
}

func moduleInfo() rule.KindInfo {
	info := kindInfo("src")
	info.MergeableAttrs[libraryAttr] = true
	return info
}

func kindInfo(source string) rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{source},
		NonEmptyAttrs:  map[string]bool{source: true},
		MergeableAttrs: map[string]bool{stubAttr: true, ppxAttr: true, ppxArgsAttr: true, "sig": true, source: true},
		ResolveAttrs:   map[string]bool{"deps": true},
	}
}

type ocamlLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	l := &ocamlLang{}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    ModuleKind,
		ExtraKinds:     []string{BinaryKind, TestKind, libraryKind, lexKind, ppxKind},
		IndexKinds:     []string{libraryKind},
		Kinds:          ocamlKinds,
		DefsPackage:    "ocaml:defs.bzl",
		ImportAttr:     "src",
		Places:         func(name string) bool { return common.HasExt(name, []string{sourceExt, interfaceExt, lexExt}) },
		IsStdLib:       IsStdLib,
		UnresolvedHint: "add an ocaml_module for that module or a # gazelle:resolve ocaml mapping on it, for example # gazelle:resolve ocaml Greet //greet",
		External:       ecosystem,
		Generate:       generateRules,
		Resolve:        l.Resolve,
	})
	return l
}

func moduleSpec(module string) resolve.ImportSpec {
	return resolve.ImportSpec{Lang: languageName, Imp: module}
}

func signatureSpec(module string) resolve.ImportSpec { return moduleSpec("signature " + module) }

func implementationSpec(signature label.Label) resolve.ImportSpec {
	return moduleSpec("implementation " + signature.String())
}

func moduleName(r *rule.Rule, fallback string) string {
	if name := r.AttrString("module_name"); name != "" {
		return syntax.ModuleName(name)
	}
	return syntax.ModuleName(fallback)
}

func importName(r *rule.Rule, module string) string {
	return memberName(r.AttrString(libraryAttr), module)
}

func memberName(library, module string) string {
	if library == "" || syntax.ModuleName(library) == module {
		return module
	}
	return "member " + syntax.ModuleName(library) + " " + module
}

func (l *ocamlLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	switch r.Kind() {
	case signatureKind:
		src := path.Base(strings.ReplaceAll(r.AttrString("src"), ":", "/"))
		return []resolve.ImportSpec{signatureSpec(importName(r, moduleName(r, strings.TrimSuffix(src, interfaceExt))))}
	case ModuleKind:
		if sig := r.AttrString("sig"); sig != "" && !strings.HasSuffix(sig, interfaceExt) {
			return []resolve.ImportSpec{implementationSpec(common.CanonicalLabel(label.New(c.RepoName, f.Pkg, r.Name()), sig))}
		}
		return l.Indexed(r, f, []resolve.ImportSpec{moduleSpec(importName(r, moduleName(r, r.Name())))})
	case libraryKind:
		if module := r.AttrString("module_name"); module != "" {
			return l.Indexed(r, f, []resolve.ImportSpec{moduleSpec(syntax.ModuleName(module))})
		}
	}
	return nil
}

func providers(c *config.Config, ix *resolve.RuleIndex, module string, from label.Label) []resolve.FindResult {
	find := func(spec resolve.ImportSpec) []resolve.FindResult {
		return ix.FindRulesByImportWithConfig(c, spec, languageName)
	}
	found := find(moduleSpec(module))
	var bare []resolve.FindResult
	for _, sig := range find(signatureSpec(module)) {
		if modules := find(implementationSpec(common.CanonicalLabel(from, sig.Label.String()))); len(modules) > 0 {
			found = append(found, modules...)
		} else {
			bare = append(bare, sig)
		}
	}
	for _, sig := range bare {
		if !slices.ContainsFunc(found, func(m resolve.FindResult) bool { return m.Label.Pkg == sig.Label.Pkg }) {
			found = append(found, sig)
		}
	}
	return found
}

func matching(found []resolve.FindResult, keep func(label.Label) bool) []resolve.FindResult {
	var out []resolve.FindResult
	for _, m := range found {
		if keep(m.Label) {
			out = append(out, m)
		}
	}
	return out
}

type writtenRule struct {
	file *rule.File
	deps []string
}

func chooseProviders(found []resolve.FindResult, module string, from label.Label, written []string) []resolve.FindResult {
	compilers := inCompiler(module)
	if compilers {
		found = matching(found, func(l label.Label) bool { return l != from })
	}
	if siblings := matching(found, func(l label.Label) bool { return l.Pkg == from.Pkg }); len(siblings) > 0 {
		return siblings
	}
	listed := matching(found, func(l label.Label) bool {
		target := common.CanonicalLabel(from, l.String())
		return slices.ContainsFunc(written, func(dep string) bool { return common.CanonicalLabel(from, dep) == target })
	})
	if len(listed) > 0 {
		return listed
	}
	subject, tests := strings.CutSuffix(strings.TrimSuffix(from.Name, clashSuffix), testSuffix)
	if compilers && (len(found) != 1 || !tests || syntax.ModuleName(subject) != module) {
		return nil
	}
	return found
}

func (l *ocamlLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	if r.Kind() == libraryKind || r.Kind() == lexKind {
		return
	}
	written := common.As[writtenRule](r.PrivateAttr(writtenKey))
	spec := l.ResolveSpecFor(c, r, from)
	spec.Find = func(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
		if override, found := common.FindRuleWithOverride(c, moduleSpec(ref.Root), languageName); found {
			return common.JSLookup{Override: override, HasOverride: true}
		}
		if member := importName(r, ref.Root); member != ref.Root {
			if siblings := chooseProviders(providers(c, ix, member, from), member, from, written.deps); len(siblings) > 0 {
				return common.JSLookup{Matches: siblings}
			}
		}
		return common.JSLookup{Matches: chooseProviders(providers(c, ix, ref.Root, from), ref.Root, from, written.deps)}
	}
	external := spec.External
	spec.External = func(name string) ([]label.Label, string) {
		if pkg, preprocesses := strings.CutPrefix(name, ppxImport); preprocesses {
			return common.LockedPackage(c, ecosystem, pkg), ""
		}
		return external(name)
	}
	spec.IsStdLib = func(module string) bool {
		return IsStdLib(module) && len(spec.Find(c, ix, common.ImportRef{Root: module}).Matches) == 0
	}
	guessed := make(map[string]bool)
	refs, ok := common.UnwrapRefImportSet(raw)
	spec.WellKnown = wellKnown(c, refs)
	if ok {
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
	dropStubDeps(r, from)
	common.KeepDeps(c, from, r)
	if !unknown || written.file == nil {
		return
	}
	generated := r.Attr("deps")
	if generated == nil {
		generated = &build.ListExpr{}
	}
	r.SetAttr("deps", common.KeepListed(from, written.file, "deps", generated))
}

func dropStubDeps(r *rule.Rule, from label.Label) {
	linked := make(map[label.Label]bool)
	for _, stub := range r.AttrStrings(stubAttr) {
		linked[common.CanonicalLabel(from, stub)] = true
	}
	deps := r.AttrStrings("deps")
	kept := slices.DeleteFunc(slices.Clone(deps), func(dep string) bool { return linked[common.CanonicalLabel(from, dep)] })
	switch {
	case len(kept) == len(deps):
	case len(kept) == 0:
		r.DelAttr("deps")
	default:
		r.SetAttr("deps", kept)
	}
}

func preludeOf(file *rule.File, r *rule.Rule) Prelude {
	var prelude Prelude
	if open := r.Attr("open"); open != nil {
		list, literal := open.(*build.ListExpr)
		prelude.Targets = !literal || len(list.List) > 0
	}
	opts := common.ExprSources(file, r.Attr("opts"))
	for i, opt := range opts {
		if module, ok := strings.CutPrefix(opt, "-open="); ok {
			prelude.Modules = append(prelude.Modules, module)
		} else if opt == "-open" && i+1 < len(opts) {
			prelude.Modules = append(prelude.Modules, opts[i+1])
		}
	}
	return prelude
}

type moduleSource struct {
	refs      []common.ImportRef
	externals []string
}

func readModule(args language.GenerateArgs, lexed lexers, impl, sig string, prelude Prelude) (moduleSource, string, error) {
	content, err := lexed.read(args.Dir, impl)
	if err != nil {
		return moduleSource{}, impl, err
	}
	module := moduleSource{refs: ParseImplementation(content, prelude), externals: Externals(content)}
	if sig == "" {
		return module, "", nil
	}
	if content, err = common.ReadOptional(filepath.Join(args.Dir, sig)); err != nil {
		return moduleSource{}, sig, err
	}
	module.refs = mergeRefs(module.refs, ParseInterface(content, prelude))
	return module, "", nil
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

func isTestSource(file string) bool { return strings.HasSuffix(file, testSuffix+sourceExt) }

func importsProgram(args language.GenerateArgs, rep common.Reporter) bool {
	for _, f := range args.RegularFiles {
		parse := ParseImplementation
		switch {
		case f == programFile:
			continue
		case strings.HasSuffix(f, interfaceExt):
			parse = ParseInterface
		case !strings.HasSuffix(f, sourceExt):
			continue
		}
		content, err := common.ReadOptional(filepath.Join(args.Dir, f))
		if err != nil {
			common.FailRead(rep.Fail, languageName, args.Rel, f, err)
			continue
		}
		if slices.Contains(common.RefRoots(parse(content, Prelude{})), syntax.ModuleName(strings.TrimSuffix(programFile, sourceExt))) {
			return true
		}
	}
	return false
}

type source struct {
	file, stem string
}

func fileSource(file string) source { return source{file, strings.TrimSuffix(file, sourceExt)} }

func (s source) interfaceFile() string { return s.stem + interfaceExt }

func written(owners *common.Owners, src source, kind string) bool {
	names, unnamed := owners.Names(src.file, kind)
	return len(names) > 0 || unnamed || owners.Unread(kind, src.stem)
}

func (d *dunePackage) sources(present map[string]bool, owners *common.Owners, files []string) []source {
	var out []source
	for _, file := range files {
		src := fileSource(file)
		if d == nil || d.builds(src.stem) || written(owners, src, ModuleKind) || written(owners, src, TestKind) {
			out = append(out, src)
		}
	}
	if d == nil {
		return out
	}
	for _, target := range slices.Sorted(maps.Keys(d.copies)) {
		src := source{d.copies[target], strings.TrimSuffix(target, sourceExt)}
		if present[src.file] && !present[target] && d.builds(src.stem) && d.kind(src.stem) == ModuleKind {
			out = append(out, src)
		}
	}
	return out
}

func kindOf(args language.GenerateArgs, owners *common.Owners, dune *dunePackage, src source, rep common.Reporter) string {
	file := src.file
	if dune != nil {
		for _, kind := range []string{TestKind, ModuleKind} {
			if (kind == ModuleKind || isTestSource(file)) && written(owners, src, kind) {
				return kind
			}
		}
		return dune.kind(src.stem)
	}
	if isTestSource(file) {
		return TestKind
	}
	if file != programFile || slices.Contains(args.RegularFiles, programFile+"i") || written(owners, src, ModuleKind) {
		return ModuleKind
	}
	if importsProgram(args, rep) {
		return ModuleKind
	}
	return BinaryKind
}

func freeName(args language.GenerateArgs, owners *common.Owners, src source) string {
	clashing := src.stem + clashSuffix
	if names, _ := owners.Names(src.file, TestKind); slices.Contains(names, clashing) {
		return clashing
	}
	if slices.ContainsFunc(args.OtherGen, func(r *rule.Rule) bool { return r.Name() == src.stem }) {
		return clashing
	}
	return src.stem
}

func targetNames(args language.GenerateArgs, owners *common.Owners, src source, kind string) []string {
	if kind != ModuleKind || !written(owners, src, ModuleKind) {
		return []string{freeName(args, owners, src)}
	}
	names, _ := owners.Names(src.file, ModuleKind)
	if src != fileSource(src.file) && !slices.ContainsFunc(existingRules(args), func(r *rule.Rule) bool {
		return r.Kind() == ModuleKind && slices.Contains(names, r.Name()) && moduleName(r, r.Name()) == syntax.ModuleName(src.stem)
	}) {
		return []string{freeName(args, owners, src)}
	}
	return slices.DeleteFunc(names, func(name string) bool { return !namedByDx(name, src.stem) })
}

func generatedRule(args language.GenerateArgs, src source, name, kind string) *rule.Rule {
	if kind == ModuleKind {
		r := rule.NewRule(ModuleKind, name)
		r.SetAttr("src", src.file)
		if name == src.stem+clashSuffix && common.ExistingRule(args.File, ModuleKind, name) == nil {
			r.SetAttr("module_name", src.stem)
		}
		return r
	}
	r := rule.NewRule(kind, name)
	if existing := common.ExistingRule(args.File, kind, name); existing == nil || existing.Attr("main") != nil {
		r.SetAttr("main", src.file)
	}
	return r
}

func (d *dunePackage) opened(module, stem string) []string {
	if d == nil || !d.builds(stem) {
		return nil
	}
	return d.pass(module).opens
}

func openFlags(modules []string) []string {
	var flags []string
	for _, module := range modules {
		flags = append(flags, "-open", module)
	}
	return flags
}

func setLibrary(r, old *rule.Rule, dune *dunePackage, src source) {
	if r.Kind() != ModuleKind {
		return
	}
	library := dune.library(src.stem)
	sig := r.AttrString("sig")
	if dune == nil || !dune.builds(src.stem) || sig != "" && !strings.HasSuffix(sig, interfaceExt) {
		library = ""
		if old != nil {
			library = old.AttrString(libraryAttr)
		}
	}
	if library != "" {
		r.SetAttr(libraryAttr, library)
	}
}

func libraryRule(args language.GenerateArgs, gen []*rule.Rule, library string, manifest []string) *rule.Rule {
	name := library
	if taken := func(r *rule.Rule) bool { return r.Name() == library && r.Kind() != libraryKind }; slices.ContainsFunc(slices.Concat(gen, args.OtherGen), taken) {
		name += clashSuffix
	}
	for _, r := range existingRules(args) {
		if r.Kind() == libraryKind && syntax.ModuleName(r.AttrString("module_name")) == syntax.ModuleName(library) {
			name = r.Name()
		}
	}
	r := rule.NewRule(libraryKind, name)
	r.SetAttr("manifest", manifest)
	r.SetAttr("module_name", library)
	return r
}

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	present := make(map[string]bool, len(args.RegularFiles))
	claimed := claimedSources(args, kinds)
	owners := common.FileOwners(args, kinds)
	var impls []string
	for _, f := range args.RegularFiles {
		present[f] = true
		if strings.HasSuffix(f, sourceExt) && !claimed(f) {
			impls = append(impls, f)
		}
	}
	lexed := readLexers(args, present)
	for target := range lexed.sources {
		present[target] = true
		if !claimed(target) {
			impls = append(impls, target)
		}
	}
	sort.Strings(impls)
	stubs := sync.OnceValue(func() stubLibraries { return readStubLibraries(args, rep) })
	rep.Adopt(adoption(args, rep, stubs))
	var result language.GenerateResult
	var claimants []common.Claimant
	dune := readDune(args, rep)
	drivers := &drivers{args: args, dune: dune}
	requireTestFolders(args, owners, dune, impls, claimed, rep)
	manifests := make(map[string][]string)
	for _, src := range dune.sources(present, owners, impls) {
		f := src.file
		kind := kindOf(args, owners, dune, src, rep)
		names := targetNames(args, owners, src, kind)
		if _, generated := lexed.sources[f]; generated {
			names = lexerModules(args, f, names)
		}
		for i, name := range names {
			if library := dune.library(src.stem); library != "" && kind == ModuleKind && i == 0 {
				manifests[library] = append(manifests[library], ":"+name)
			}
			r := generatedRule(args, src, name, kind)
			sigFile := ""
			if present[src.interfaceFile()] {
				sigFile = src.interfaceFile()
				r.SetAttr("sig", sigFile)
			}
			var prelude Prelude
			old := common.ExistingRule(args.File, r.Kind(), name)
			if old != nil && enters(args, old, f) {
				if kind == ModuleKind {
					r.SetAttr("src", old.AttrString("src"))
				}
				sig := old.AttrString("sig")
				if _, local := common.LocalSource(args.Rel, sig); sig != "" && (!local || !strings.HasSuffix(sig, interfaceExt)) {
					r.SetAttr("sig", sig)
				}
				if deps := old.Attr("deps"); deps != nil {
					r.SetPrivateAttr(writtenKey, writtenRule{file: args.File, deps: common.ExprSources(args.File, deps)})
				}
				prelude = preludeOf(args.File, old)
			}
			if old == nil {
				prelude.Modules = dune.opened(moduleName(r, src.stem), src.stem)
				if opts := openFlags(prelude.Modules); len(opts) > 0 {
					r.SetAttr("opts", opts)
				}
			}
			setLibrary(r, old, dune, src)
			result.Gen = append(result.Gen, r)
			module, file, err := readModule(args, lexed, f, sigFile, prelude)
			if err != nil {
				common.FailRead(rep.Fail, languageName, args.Rel, file, err)
			}
			linkStubs(args, r, module.externals, stubs)
			used := drivers.use(r, old, src)
			result.Imports = append(result.Imports, common.WrapRefImportSet(slices.Concat(module.refs, used.imports())))
			claimants = append(claimants, common.Claimant{Name: name, Source: path.Join(args.Rel, f), Kind: r.Kind()})
		}
	}
	for _, driver := range drivers.rules {
		result.Gen = append(result.Gen, driver)
		result.Imports = append(result.Imports, common.WrapRefImportSet(ppx{libraries: driver.AttrStrings(librariesAttr)}.imports()))
	}
	for _, lex := range lexed.rules {
		result.Gen = append(result.Gen, lex)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	unnamed := dune.unnamedLibraries(args.RegularFiles)
	for _, library := range unnamed {
		if len(manifests[library]) > 0 {
			result.Gen = append(result.Gen, libraryRule(args, result.Gen, library, manifests[library]))
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "ocaml: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	for _, r := range result.Gen {
		if slices.Contains([]string{ModuleKind, libraryKind, lexKind, ppxKind}, r.Kind()) {
			common.MarkFixtureTestonly(args, r)
		}
	}
	orphaned := func(r *rule.Rule) bool { return r.Kind() == lexKind && !present[r.AttrString("src")] }
	outs := common.RuleOutputs(slices.DeleteFunc(existingRules(args), orphaned)...)
	for _, file := range dune.unwritten(present) {
		if !outs[file] && !declaresModule(args, syntax.ModuleName(strings.TrimSuffix(file, sourceExt))) {
			common.NoticeSkippedFile(path.Join(args.Rel, file), "is written by a dune rule that dx does not translate; add a rule that writes it")
		}
	}
	var owns func(r *rule.Rule) bool
	gone := func(target string) bool {
		name, local := common.LocalSource(args.Rel, target)
		named := func(r *rule.Rule) bool { return r.Name() == name }
		return local && !slices.ContainsFunc(result.Gen, named) && !slices.ContainsFunc(existingRules(args), func(r *rule.Rule) bool {
			return named(r) && (r.Kind() != ModuleKind || !owns(r))
		})
	}
	owns = func(r *rule.Rule) bool {
		if r.Kind() == libraryKind {
			library, manifest := r.AttrString("module_name"), common.ExprSources(args.File, r.Attr("manifest"))
			named := dune.names(library) && !slices.Contains(unnamed, library)
			return library != "" && (named || len(manifest) > 0 && !slices.ContainsFunc(manifest, func(target string) bool { return !gone(target) }))
		}
		if r.Kind() == lexKind {
			_, local := common.LocalSource(args.Rel, r.AttrString("src"))
			return local && r.AttrString("src") != "" && orphaned(r)
		}
		if r.Kind() == ppxKind {
			return dune != nil && generatedDriver(r) && !drivers.kept(r, result.Gen)
		}
		attr := entryAttr(r)
		unread := r.Attr(attr) != nil && len(common.ExprSources(args.File, r.Attr(attr))) == 0
		return r.Kind() != signatureKind && !unread && !slices.ContainsFunc(entrySources(args, r), func(src string) bool {
			return strings.ContainsAny(src, ":/@") || present[src] || outs[src]
		})
	}
	result = common.MergeStaleOwned(args, result, kinds, owns)
	result.Empty = append(result.Empty, lostClashModules(args, kinds, result, owns)...)
	return result
}

func declaresModule(args language.GenerateArgs, module string) bool {
	return slices.ContainsFunc(existingRules(args), func(r *rule.Rule) bool {
		return r.Kind() == ModuleKind && moduleName(r, r.Name()) == module
	})
}

func lostClashModules(args language.GenerateArgs, kinds map[string]rule.KindInfo, result language.GenerateResult, owns func(*rule.Rule) bool) []*rule.Rule {
	if args.File == nil {
		return nil
	}
	entries := common.NewEntries(args, kinds)
	var lost []*rule.Rule
	for _, r := range args.File.Rules {
		named := func(other *rule.Rule) bool { return other.Name() == r.Name() }
		module := r.AttrString("module_name")
		if r.Kind() != ModuleKind || r.Name() != module+clashSuffix || path.Base(r.AttrString("src")) != module+sourceExt {
			continue
		}
		if r.ShouldKeep() || common.Commented(args.File, r) || !slices.Equal(entries.EditedAttrs(r), []string{"module_name"}) {
			continue
		}
		if owns(r) && !slices.ContainsFunc(result.Gen, named) && !slices.ContainsFunc(result.Empty, named) {
			lost = append(lost, rule.NewRule(ModuleKind, r.Name()))
		}
	}
	return lost
}

func entryAttr(r *rule.Rule) string {
	if r.Kind() == ModuleKind {
		return "src"
	}
	return "main"
}

func entrySources(args language.GenerateArgs, r *rule.Rule) []string {
	attr := entryAttr(r)
	if r.Kind() != ModuleKind && r.Attr(attr) == nil && slices.Contains(executableKinds, r.Kind()) {
		return []string{path.Base(r.Name()) + sourceExt}
	}
	sources := common.ExprSources(args.File, r.Attr(attr))
	for i, source := range sources {
		if name, local := common.LocalSource(args.Rel, source); local {
			sources[i] = lexedOutput(args, name, source)
		}
	}
	return sources
}

func enters(args language.GenerateArgs, r *rule.Rule, file string) bool {
	return slices.ContainsFunc(entrySources(args, r), func(src string) bool {
		name, local := common.LocalSource(args.Rel, src)
		return local && name == file
	})
}

func regenerates(kind, name, file string) bool {
	if isTestSource(file) {
		stem := strings.TrimSuffix(file, sourceExt)
		return kind == TestKind && (name == stem || name == stem+clashSuffix)
	}
	return kind == ModuleKind
}

func claimedSources(args language.GenerateArgs, kinds map[string]rule.KindInfo) func(file string) bool {
	owners := common.FileOwners(args, kinds)
	return func(file string) bool {
		return slices.ContainsFunc(owners.Of(file), func(o common.Owner) bool {
			return o.Ours() && strings.HasPrefix(o.Kind, "ocaml_") && !regenerates(o.Kind, o.Name, file)
		}) || slices.ContainsFunc(existingRules(args), func(r *rule.Rule) bool {
			implied := slices.Contains(executableKinds, r.Kind()) && r.Attr("main") == nil
			return (implied || slices.Contains(args.OtherGen, r)) && !regenerates(r.Kind(), r.Name(), file) && enters(args, r, file)
		})
	}
}

func existingRules(args language.GenerateArgs) []*rule.Rule {
	var rules []*rule.Rule
	if args.File != nil {
		rules = append(rules, args.File.Rules...)
	}
	return append(rules, args.OtherGen...)
}

func generatedOpts(_ language.GenerateArgs, r *rule.Rule, _ build.Expr) bool {
	opts := r.AttrStrings("opts")
	for i := 0; i < len(opts); i += 2 {
		if opts[i] != "-open" || i+1 == len(opts) {
			return false
		}
	}
	return len(opts) > 0
}

func init() {
	common.JudgeWrittenAttr("opts", []string{ModuleKind}, generatedOpts)
	common.RegisterLanguage(NewLanguage)
	common.RegisterReexport("ocaml_library", "manifest")
}
