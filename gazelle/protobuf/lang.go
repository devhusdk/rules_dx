package protobuf

import (
	"context"
	"maps"
	"path"
	"path/filepath"
	"slices"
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
	languageName = "protobuf"
	optionDeps   = "option_deps"
	rustKind     = "rust_proto_library"
	rustSuffix   = "_rs"
	rustDefs     = "@rules_dx//rust:proto.bzl"
	tsKind       = "typescript_proto_library"
	tsSuffix     = "_ts"
	tsModule     = "aspect_rules_ts"
	tsPackage    = "@bufbuild/protobuf"
	tsRuntime    = "//:node_modules/" + tsPackage
	tsDefs       = "@rules_dx//typescript:proto.bzl"
	csKind       = "csharp_proto_library"
	csSuffix     = "_cs"
	csModule     = "rules_dx"
	csDefs       = "@rules_dx//csharp:proto.bzl"
)

var csRuntime = "@" + common.HubName("nuget") + "//google.protobuf"

const (
	csGRPCPackage = "grpc.core.api"
	csServices    = "services"
)

var kinds = withBindings(map[string]rule.KindInfo{
	LibraryKind:  libraryKindInfo(),
	upstreamKind: {},
	rustKind:     protoRefKind(),
	tsKind:       tsKindInfo(),
	csKind:       csKindInfo(),
})

func libraryKindInfo() rule.KindInfo {
	info := common.LibraryKindInfo("data", common.StripImportPrefixAttr)
	info.ResolveAttrs[optionDeps] = true
	return info
}

func protoRefKind() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"proto"},
		NonEmptyAttrs:  map[string]bool{"proto": true},
		MergeableAttrs: map[string]bool{"proto": true},
	}
}

func tsKindInfo() rule.KindInfo {
	info := protoRefKind()
	info.MergeableAttrs = map[string]bool{"proto": true, "deps": true}
	return info
}

func csKindInfo() rule.KindInfo {
	info := tsKindInfo()
	info.MergeableAttrs[csServices] = true
	info.ResolveAttrs = map[string]bool{"deps": true}
	return info
}

func withBindings(kinds map[string]rule.KindInfo) map[string]rule.KindInfo {
	maps.Copy(kinds, bindingKinds())
	return kinds
}

func extraKindDefs() map[string]string {
	defs := bindingKindDefs()
	defs[rustKind] = rustDefs
	defs[tsKind] = tsDefs
	defs[csKind] = csDefs
	return defs
}

const (
	writtenKey = "dx_written_library"
	protoKey   = "dx_proto_library"
)

type writtenLibrary struct {
	file *rule.File
	rule *rule.Rule
}

type protoLang struct {
	*common.SingleLang
	files fileCache
}

func (l *protoLang) Before(ctx context.Context) {
	l.SingleLang.Before(ctx)
	l.files = fileCache{}
}

func NewLanguage() language.Language {
	defs := extraKindDefs()
	l := &protoLang{files: fileCache{}}
	l.SingleLang = common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          kinds,
		DefsPackage:    "protobuf:defs.bzl",
		ExtraKinds:     slices.Sorted(maps.Keys(defs)),
		KindDefs:       defs,
		IndexKinds:     []string{upstreamKind},
		ImportAttr:     "srcs",
		Identity:       func(name string) string { return name },
		PathIdentity:   true,
		IsImportSource: func(name string) bool { return common.HasExt(name, SupportedExts) },
		SourceSets:     pickSourceFolder,
		UnresolvedHint: "add a protobuf_library that owns that file or an exact # gazelle:resolve protobuf mapping",
		Generate: func(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return l.generateRules(args, kinds, rep)
		},
		Resolve: l.Resolve,
	})
	return l
}

func (l *protoLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	if r.Kind() == goKind {
		l.resolveBinding(c, ix, r, raw, from, keyGoProto, "the protobuf_library has no Go binding; add option go_package to it", goGRPCDeps(c, ix, r, from))
		return
	}
	if r.Kind() == csKind {
		runtime := []string{csRuntime}
		if r.Attr(csServices) != nil {
			grpc, _ := common.ExternalLabels(c, "nuget", csGRPCPackage)
			for _, dep := range grpc {
				runtime = append(runtime, dep.String())
			}
		}
		l.resolveBinding(c, ix, r, raw, from, keyCSProto, "the protobuf_library has no C# binding", runtime)
		return
	}
	spec := l.ResolveSpecFor(c, r, from)
	spec.External = func(name string) ([]label.Label, string) {
		dep, ok := WellKnownLabel(c, name)
		if !ok {
			return nil, ""
		}
		return []label.Label{dep}, ""
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
	if r.Kind() == LibraryKind {
		spec.Attr = optionDeps
		options := l.files.library(filepath.Join(c.RepoRoot, from.Pkg), r).OptionImports
		common.ResolveSingle(c, ix, r, common.WrapImportSet(options), from, spec)
		l.keepUnreadOptionDeps(c, r, from)
	}
}

func (l *protoLang) keepUnreadOptionDeps(c *config.Config, r *rule.Rule, from label.Label) {
	old, ok := r.PrivateAttr(writtenKey).(writtenLibrary)
	if !ok || old.rule.Attr(optionDeps) == nil {
		return
	}
	srcs, unread := common.ReadItems(old.file, old.rule.Attr("srcs"))
	if len(unread) == 0 && !slices.ContainsFunc(srcs, func(src *build.StringExpr) bool {
		name, local := common.LocalSource(from.Pkg, src.Value)
		return !local || !l.files.has(filepath.Join(c.RepoRoot, from.Pkg, name))
	}) {
		return
	}
	r.SetAttr(optionDeps, common.KeepListed(from, old.file, optionDeps, r.Attr(optionDeps)))
}

func (l *protoLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	defer common.UnmapKinds(c, f, kinds)()
	if r.Kind() == rustKind {
		return rustImports(r, f)
	}
	if r.Kind() == tsKind {
		return tsImports(c, r, f)
	}
	if r.Kind() == csKind {
		return l.csImports(c, r, f)
	}
	if isBindingKind(r.Kind()) {
		return l.bindingImports(c, r, f)
	}
	specs := l.SingleLang.Imports(c, r, f)
	if len(specs) > 0 {
		for i := range specs {
			if common.HasExt(specs[i].Imp, SupportedExts) {
				specs[i].Imp = common.ImportPath(r, f.Pkg, specs[i].Imp)
			}
		}
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: bindingKey(keyLibrary, protoLabel(c, f.Pkg, r.Name()))})
	}
	return specs
}

func (l *protoLang) source(c *config.Config, pkg, src string) File {
	file, err := l.files.get(filepath.Join(c.RepoRoot, pkg, src))
	if err != nil {
		l.FailRead(pkg, src, err)
	}
	return file
}

func (l *protoLang) resolveBinding(c *config.Config, ix *resolve.RuleIndex, r *rule.Rule, raw any, from label.Label, key, hint string, base []string) {
	names, ok := common.UnwrapImportSet(raw)
	if !ok {
		return
	}
	defer common.KeepComputed(r, from)
	spec := l.ResolveSpecFor(c, r, from)
	proto := common.MustAs[*rule.Rule](r.PrivateAttr(protoKey))
	deps := map[string]bool{}
	for _, dep := range base {
		deps[dep] = true
	}
	for _, name := range names {
		if strings.HasPrefix(name, "google/protobuf/") {
			continue
		}
		owner, chosen := common.ChosenProvider(c, ix, proto, label.New(from.Repo, from.Pkg, proto.Name()), languageName, name)
		if !chosen {
			continue
		}
		if owner = common.CanonicalLabel(from, owner.String()); owner.Repo == "" {
			owner.Repo = c.RepoName
		}
		own := bindingKey(key, owner.String())
		found := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: own}, languageName)
		switch len(found) {
		case 0:
			library := resolve.ImportSpec{Lang: languageName, Imp: bindingKey(keyLibrary, owner.String())}
			if len(ix.FindRulesByImportWithConfig(c, library, languageName)) > 0 {
				spec.FailUnresolved(from, name, name, hint)
			}
		case 1:
			if found[0].Label != from {
				deps[found[0].Label.Rel(from.Repo, from.Pkg).String()] = true
			}
		default:
			spec.FailAmbiguous(from, name, common.FormatMatches(found))
		}
	}
	if len(deps) == 0 {
		r.DelAttr("deps")
		return
	}
	r.SetAttr("deps", common.KeepSelects(from, slices.Sorted(maps.Keys(deps))))
}

func (l *protoLang) generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	files := l.files
	parsed := map[string]common.ParsedSource{}
	result := common.GenerateSingleDir(args, map[string]rule.KindInfo{LibraryKind: kinds[LibraryKind]}, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(file string) bool { return common.HasExt(file, SupportedExts) },
		IsMainFile:   func(string) bool { return false },
		DirName:      DirTargetName,
		Parse: func(content []byte) common.ParsedSource {
			file := Parse(content)
			return common.ParsedSource{Imports: file.Imports, Facts: file}
		},
		Mentions: func(content []byte) []string { return Parse(content).OptionImports },
		Parsed:   parsed,
		MakeRule: func(name string, srcs []string, _ []string) *rule.Rule {
			if !strings.HasSuffix(name, suffix) {
				name += suffix
			}
			r := rule.NewRule(LibraryKind, name)
			r.SetAttr("srcs", srcs)
			r.SetAttr(common.StripImportPrefixAttr, l.importRoot(args.Config, args.Rel, writtenStrip(args.File, name)))
			return r
		},
		Wrap: common.WrapImportSet,
	}, rep)
	for path, src := range parsed {
		files[path] = common.MustAs[File](src.Facts)
	}
	if len(result.Gen) == 0 && len(result.Empty) == 0 {
		return result
	}
	setLibraryData(args, result, files)
	result = addRustLibraries(args, result, files)
	result = addTypeScriptLibraries(args, result)
	result = addCSharpLibraries(args, result, files)
	return addBindings(args, result, files, l.Fail)
}

func writtenStrip(file *rule.File, name string) string {
	if file == nil {
		return ""
	}
	for _, r := range file.Rules {
		if r.Name() == name {
			return r.AttrString(common.StripImportPrefixAttr)
		}
	}
	return ""
}

func addRustLibraries(args language.GenerateArgs, result language.GenerateResult, files fileCache) language.GenerateResult {
	if !common.UsesCargo(args.Config.RepoRoot) {
		return result
	}
	// Why: prost-build stops on a file with an edition, so its Rust library could not be built.
	return addProtoRefs(args, result, func(lib *rule.Rule) bool { return !files.library(args.Dir, lib).HasEdition }, rustKind, rustSuffix)
}

func setLibraryData(args language.GenerateArgs, result language.GenerateResult, files fileCache) {
	tonic := common.UsesCargo(args.Config.RepoRoot)
	tonicRuntime := common.RulesDxLabel(args.Config, "rust", "tonic_runtime").String()
	entries := common.NewEntries(args, kinds)
	for _, lib := range result.Gen {
		if lib.Kind() != LibraryKind {
			continue
		}
		var data []string
		if tonic && files.library(args.Dir, lib).HasService {
			data = append(data, tonicRuntime)
		}
		if old := entries.Existing(lib); old != nil {
			lib.SetPrivateAttr(writtenKey, writtenLibrary{file: args.File, rule: old})
		}
		entries.Set(lib, "data", data, func(entry string, _ common.EntryKind) bool { return tonic && entry == tonicRuntime })
	}
}

func addTypeScriptLibraries(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	runtimes, _ := common.ExternalLabels(args.Config, "npm", tsPackage)
	atRoot := func(l label.Label) bool { return l.Pkg == "" }
	if !slices.ContainsFunc(runtimes, atRoot) && !common.ModuleDeps(args.Config.RepoRoot)[tsModule] {
		return result
	}
	return addProtoRefs(args, result, everyLibrary, tsKind, tsSuffix)
}

func addCSharpLibraries(args language.GenerateArgs, result language.GenerateResult, files fileCache) language.GenerateResult {
	if !strings.Contains(common.ModuleText(args.Config.RepoRoot), `"`+common.HubName("nuget")+`"`) || !common.ModuleDeps(args.Config.RepoRoot)[csModule] {
		return result
	}
	result = addProtoRefs(args, result, everyLibrary, csKind, csSuffix)
	for _, r := range result.Gen {
		if r.Kind() != csKind {
			continue
		}
		lib := common.MustAs[*rule.Rule](r.PrivateAttr(protoKey))
		var services []string
		for _, src := range lib.AttrStrings("srcs") {
			if files[filepath.Join(args.Dir, src)].HasService {
				services = append(services, path.Base(src))
			}
		}
		if len(services) == 0 {
			continue
		}
		if grpc, _ := common.ExternalLabels(args.Config, "nuget", csGRPCPackage); len(grpc) > 0 {
			r.SetAttr(csServices, services)
		}
	}
	return result
}

func everyLibrary(*rule.Rule) bool { return true }

func addProtoRefs(args language.GenerateArgs, result language.GenerateResult, supported func(lib *rule.Rule) bool, kind, suffix string) language.GenerateResult {
	var refs []*rule.Rule
	var refImports []any
	for i, lib := range result.Gen {
		if lib.Kind() != LibraryKind || !supported(lib) {
			continue
		}
		r := rule.NewRule(kind, lib.Name()+suffix)
		r.SetAttr("proto", ":"+lib.Name())
		r.SetPrivateAttr(protoKey, lib)
		switch kind {
		case tsKind:
			r.SetAttr("deps", []string{tsRuntime})
		case csKind:
			r.SetAttr("deps", []string{csRuntime})
		}
		common.InheritTestonly(args.File, kinds[LibraryKind], lib, r)
		if common.ShouldSetVisibility(args) {
			r.SetAttr("visibility", []string{"//visibility:public"})
		}
		var imp any
		if kind == csKind {
			imp = result.Imports[i]
		}
		refs = append(refs, r)
		refImports = append(refImports, imp)
	}
	result.Gen = append(result.Gen, refs...)
	result.Imports = append(result.Imports, refImports...)
	entries := common.NewEntries(args, kinds)
	for _, r := range result.Empty {
		if existing := common.ExistingRule(args.File, kind, r.Name()+suffix); r.Kind() == LibraryKind && existing != nil && entries.Unedited(existing) {
			result.Empty = append(result.Empty, rule.NewRule(kind, r.Name()+suffix))
		}
	}
	return result
}

func rustImports(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	proto, err := label.Parse(r.AttrString("proto"))
	if err != nil {
		return nil
	}
	crate := strings.NewReplacer("-", "_", "/", "_").Replace(proto.Name)
	if name := transformedCrate(f, proto); name != "" {
		crate = name
	}
	return []resolve.ImportSpec{{Lang: "rust", Imp: crate}}
}

func transformedCrate(f *rule.File, proto label.Label) string {
	if f == nil {
		return ""
	}
	local := func(target label.Label) string {
		if target = target.Abs("", f.Pkg); target.Repo != "" || target.Pkg != f.Pkg {
			return ""
		}
		return target.Name
	}
	names := map[string]string{}
	data := map[string][]string{}
	for _, r := range f.Rules {
		switch r.Kind() {
		case "rust_proto_transform":
			names[r.Name()] = r.AttrString("crate_name")
		case LibraryKind, upstreamKind:
			data[r.Name()] = r.AttrStrings("data")
		}
	}
	for _, dep := range data[local(proto)] {
		if target, err := label.Parse(dep); err == nil && names[local(target)] != "" {
			return names[local(target)]
		}
	}
	return ""
}

func tsImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil {
		return nil
	}
	var specs []resolve.ImportSpec
	for _, lib := range f.Rules {
		if !common.IsSiblingLabel(c, f.Pkg, r.AttrString("proto"), lib.Name()) || !isLibrary(lib) {
			continue
		}
		for _, src := range common.LocalSources(f, lib, "srcs") {
			stem := strings.TrimSuffix(src, ".proto")
			specs = append(specs, resolve.ImportSpec{Lang: "typescript", Imp: path.Join(f.Pkg, stem+"_pb")})
		}
	}
	return specs
}

func (l *protoLang) csImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil {
		return nil
	}
	var specs []resolve.ImportSpec
	seen := map[string]bool{}
	for _, lib := range f.Rules {
		if !common.IsSiblingLabel(c, f.Pkg, r.AttrString("proto"), lib.Name()) || !isLibrary(lib) {
			continue
		}
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: bindingKey(keyCSProto, protoLabel(c, f.Pkg, lib.Name()))})
		for _, src := range common.LocalSources(f, lib, "srcs") {
			if ns := l.source(c, f.Pkg, src).CSharpNamespace; ns != "" && !seen[ns] {
				seen[ns] = true
				specs = append(specs, resolve.ImportSpec{Lang: "csharp", Imp: ns})
			}
		}
	}
	return specs
}

func init() { common.RegisterLanguage(NewLanguage) }
