package cc

import (
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/merger"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/repo"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/buildtools/build"
)

const (
	languageName = "cc"
	needsMainKey = "_cc_needs_main"
)

func libraryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs", "hdrs"},
		NonEmptyAttrs: map[string]bool{"srcs": true, "hdrs": true},
		MergeableAttrs: map[string]bool{
			"srcs":      true,
			"hdrs":      true,
			"deps":      true,
			textualHdrs: true,
			extraInputs: true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

func qtLibraryKindInfo() rule.KindInfo {
	info := libraryKindInfo()
	info.MatchAttrs = append(info.MatchAttrs, mocHdrs)
	info.NonEmptyAttrs[mocHdrs] = true
	info.MergeableAttrs[mocHdrs] = true
	info.MergeableAttrs["modules"] = true
	info.MergeableAttrs[mocSrcs] = true
	return info
}

var ccKinds = map[string]rule.KindInfo{
	LibraryKind:   libraryKindInfo(),
	QtLibraryKind: qtLibraryKindInfo(),
	TestKind:      common.LibraryKindInfo(extraInputs),
	QtTestKind:    common.LibraryKindInfo("modules", mocSrcs, mocHdrs, extraInputs),
	BinaryKind:    common.LibraryKindInfo(extraInputs),
	BenchKind:     common.LibraryKindInfo(extraInputs),
	FuzzKind:      common.LibraryKindInfo(extraInputs),
	QtBinaryKind:  common.LibraryKindInfo("modules", mocSrcs, extraInputs),
	CudaKind: {
		NonEmptyAttrs: map[string]bool{"srcs": true, "hdrs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"hdrs": true,
			"deps": true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	},
	CudaBinaryKind: common.LibraryKindInfo(),
	CudaBenchKind:  common.LibraryKindInfo(),
	common.NodeAddonKind: {
		NonEmptyAttrs:  map[string]bool{"srcs": true, "library": true},
		MergeableAttrs: map[string]bool{"srcs": true, "deps": true},
		ResolveAttrs:   map[string]bool{"deps": true},
	},
	QtModuleKind: indexOnlyKinds[QtModuleKind],
	QtRustKind:   indexOnlyKinds[QtRustKind],
}

func configureCuda(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	if f == nil {
		return
	}
	for _, d := range f.Directives {
		if d.Key != common.CudaArchsDirective {
			continue
		}
		archs := strings.Fields(d.Value)
		if len(archs) == 0 {
			rep.Fail(common.InPackage(rel), "cc: %s: # gazelle:%s needs at least one arch", rel, common.CudaArchsDirective)
			continue
		}
		c.Exts[common.CudaArchsDirective] = archs
	}
}

var leafKinds = map[string]bool{TestKind: true, BinaryKind: true, BenchKind: true, FuzzKind: true, CudaBenchKind: true, QtTestKind: true, QtBinaryKind: true, common.NodeAddonKind: true}

var indexKinds = []string{CudaKind, QtLibraryKind, QtModuleKind, QtRustKind}

type ccLang struct {
	*common.SingleLang
	libraryIncludes map[label.Label][]string
	undeclared      map[string]string
	removed         []label.Label
}

func (l *ccLang) GenerateRules(args language.GenerateArgs) language.GenerateResult {
	if folder, ok := common.FlutterDesktopFolder(args.Config, args.Rel); ok {
		if folder == args.Rel {
			common.NoticeSkippedFile(folder, "is in no target: the Flutter tool builds it, and rules_dx has no Flutter desktop app rule yet")
		}
		args.RegularFiles, args.GenFiles, args.Subdirs = nil, nil, nil
	}
	result := l.SingleLang.GenerateRules(args)
	var written []*rule.Rule
	if args.File != nil {
		written = args.File.Rules
	}
	defer common.UnmapMacros(args.Config, args.File, l.Kinds())()
	exportIncluded(args, &result)
	l.noteUndeclaredModules(args)
	l.noteRemoved(args, written, result)
	settleOwnHeaders(args, result, l)
	return result
}

func (l *ccLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	defer common.UnmapMacros(c, f, l.Kinds())()
	return slices.Concat(l.headerImports(c, r, f), l.implementedHeaders(c, r, f), swiftModules(r, f), nodeAddonImports(r, f))
}

func (l *ccLang) Resolve(c *config.Config, ix *resolve.RuleIndex, rc *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	defer common.KeepDeps(c, from, r)
	if set, ok := raw.(common.ImportSet); ok {
		set.Names = l.providedIncludes(c, ix, set.Names)
		raw = set
	}
	var mainIncludes []string
	if set, ok := raw.(common.ImportSet); ok && r.PrivateAttr(needsMainKey) != nil && !common.DependsOn(r, "deps", hasMain) {
		matches := ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: testMainName, Imp: from.Pkg}, languageName)
		if len(matches) == 1 {
			library := matches[0].Label
			mainIncludes = l.libraryIncludes[label.New("", library.Pkg, library.Name)]
			set.Projects = append(slices.Clip(set.Projects), library.Rel(from.Repo, from.Pkg).String())
		} else {
			for _, include := range set.Names {
				if library, found := declaredProvider(c, headerMains(), include); found && !slices.Contains(set.Projects, library) {
					set.Projects = append(slices.Clip(set.Projects), library)
				}
			}
		}
		raw = set
	}
	if set, ok := raw.(common.ImportSet); ok && leafKinds[r.Kind()] && r.Attr("dynamic_deps") == nil {
		set.Projects = slices.Clip(set.Projects)
		for _, library := range l.implementations(c, ix, slices.Concat(set.Names, mainIncludes), r.AttrStrings("deps"), from) {
			if !slices.Contains(set.Projects, library) {
				set.Projects = append(set.Projects, library)
			}
		}
		raw = set
	}
	l.SingleLang.Resolve(c, ix, rc, r, raw, from)
	l.dropRemoved(r, from)
}

func (l *ccLang) noteRemoved(args language.GenerateArgs, written []*rule.Rule, result language.GenerateResult) {
	repo := ""
	if args.Config != nil {
		repo = args.Config.RepoName
	}
	for _, gone := range result.Empty {
		existing := common.ExistingRule(args.File, gone.Kind(), gone.Name())
		if existing == nil || existing.ShouldKeep() || slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == gone.Name() }) {
			continue
		}
		l.removed = append(l.removed, label.New(repo, args.Rel, gone.Name()))
	}
	if args.File == nil || len(l.removed) == 0 {
		return
	}
	rewritten := slices.Concat(written, result.Gen)
	for i, r := range slices.Concat(args.File.Rules, result.Gen) {
		if _, ours := ccKinds[r.Kind()]; ours && !r.ShouldKeep() && r.Attr("deps") != nil && !rule.ShouldKeep(r.Attr("deps")) {
			l.dropRemoved(rewritten[i], label.New(repo, args.Rel, r.Name()))
		}
	}
}

func (l *ccLang) dropRemoved(r *rule.Rule, from label.Label) {
	deps, listed := r.Attr("deps").(*build.ListExpr)
	if !listed {
		return
	}
	left := slices.DeleteFunc(slices.Clone(deps.List), func(dep build.Expr) bool {
		written, ok := dep.(*build.StringExpr)
		return ok && !rule.ShouldKeep(dep) && slices.Contains(l.removed, common.CanonicalLabel(from, written.Value))
	})
	switch {
	case len(left) == len(deps.List):
	case len(left) == 0:
		r.DelAttr("deps")
	default:
		kept := *deps
		kept.List = left
		r.SetAttr("deps", &kept)
	}
}

func hasMain(dep label.Label) bool { return strings.Contains(dep.Name, "main") }

func swiftModules(r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil || r.Kind() != LibraryKind {
		return nil
	}
	var specs []resolve.ImportSpec
	from := label.New("", f.Pkg, r.Name())
	for _, written := range r.AttrStrings("aspect_hints") {
		hint := common.CanonicalLabel(from, written)
		for _, other := range f.Rules {
			if other.Kind() != "swift_interop_hint" || label.New("", f.Pkg, other.Name()) != hint {
				continue
			}
			if module := other.AttrString("module_name"); module != "" {
				specs = append(specs, resolve.ImportSpec{Lang: "swift", Imp: module})
			}
		}
	}
	return specs
}

func (l *ccLang) headerImports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	specs := l.SingleLang.Imports(c, r, f)
	if f == nil || r.Kind() != LibraryKind && !slices.Contains(indexKinds, r.Kind()) {
		return specs
	}
	add := func(spec resolve.ImportSpec) {
		if !slices.Contains(specs, spec) {
			specs = append(specs, spec)
		}
	}
	if moc := r.Attr(mocHdrs); moc != nil {
		headers := rule.NewRule(r.Kind(), r.Name())
		headers.SetAttr("hdrs", moc)
		for _, spec := range l.SingleLang.Imports(c, headers, f) {
			add(spec)
		}
	}
	written := slices.Concat(common.LocalSources(f, r, "hdrs"), common.LocalSources(f, r, mocHdrs), generatedHeaders(f, r))
	for _, include := range includePaths(f.Pkg, r, written) {
		add(resolve.ImportSpec{Lang: languageName, Imp: include})
	}
	for _, header := range slices.Concat(producedHeaders(f, r), generatedHeaders(f, r)) {
		add(resolve.ImportSpec{Lang: languageName, Imp: path.Join(f.Pkg, header)})
		add(resolve.ImportSpec{Lang: languageName, Imp: path.Base(header)})
	}
	return l.Indexed(r, f, specs)
}

func generatedHeaders(f *rule.File, r *rule.Rule) []string {
	return slices.DeleteFunc(common.GeneratedSources(f, r, "hdrs"), func(name string) bool { return !isCudaLibraryHeader(name) })
}

func isPlaced(name string) bool {
	return IsSource(name) || IsHeader(name) || IsCudaSource(name) || IsCudaHeader(name)
}

func NewLanguage() language.Language {
	return &ccLang{libraryIncludes: map[label.Label][]string{}, SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		Kinds:        ccKinds,
		DefsPackage:  "cc:defs.bzl",
		ExtraKinds:   []string{CudaKind, CudaBinaryKind, CudaBenchKind, TestKind, QtLibraryKind, QtTestKind, BinaryKind, BenchKind, FuzzKind, QtBinaryKind, QtModuleKind, QtRustKind, common.NodeAddonKind},
		KindDefs: map[string]string{
			common.NodeAddonKind: "@rules_dx//javascript:defs.bzl",
			CudaKind:             "@rules_dx//cuda:defs.bzl",
			CudaBinaryKind:       "@rules_dx//cuda:defs.bzl",
			CudaBenchKind:        "@rules_dx//cuda:defs.bzl",
			QtLibraryKind:        "@rules_dx//qt:defs.bzl",
			QtTestKind:           "@rules_dx//qt:defs.bzl",
			QtBinaryKind:         "@rules_dx//qt:defs.bzl",
			QtModuleKind:         "@rules_dx//qt:defs.bzl",
			QtRustKind:           "@rules_dx//qt:rust.bzl",
		},
		IndexKinds:     indexKinds,
		Directives:     []string{common.CudaArchsDirective},
		ConfigureExt:   configureCuda,
		ImportAttr:     "hdrs",
		Identity:       HeaderIdentity,
		PathIdentity:   true,
		QualifiedIDs:   func(path string) ([]string, error) { return HeaderBasename(path), nil },
		Lookups:        IncludeKeys,
		WellKnown:      wellKnown,
		IsImportSource: isCudaLibraryHeader,
		IsIndexSource:  isCudaLibraryHeader,
		Places:         isPlaced,
		CompileDeps:    []string{"implementation_deps"},
		UnnamedKinds:   []string{QtModuleKind, QtRustKind},
		ForeignKinds:   []string{"cmake_library", "make_library"},
		UnresolvedHint: "includes with a directory resolve by workspace or package-relative path; otherwise add a local one-header library or an exact # gazelle:resolve mapping",
		LocalHint:      missingSchemaBinding,
		Generate:       generateRules,
	})}
}

var schemaHeaders = []struct{ header, schema string }{
	{".capnp.h", ".capnp"},
	{"_generated.h", ".fbs"},
	{"_types.h", ".thrift"},
	{"_constants.h", ".thrift"},
	{".grpc.pb.h", ".proto"},
	{".pb.h", ".proto"},
}

func missingSchemaBinding(c *config.Config, pkg, name string) string {
	if common.ModuleDeps(c.RepoRoot)["rules_cc"] {
		return ""
	}
	for _, h := range schemaHeaders {
		stem, ok := strings.CutSuffix(name, h.header)
		if !ok {
			continue
		}
		for _, schema := range []string{stem + h.schema, path.Join(pkg, stem+h.schema)} {
			if common.IsFile(c, schema) {
				return "run `dx add --apply bazel:rules_cc <version>`, because the C++ binding of " + schema + " is written only then"
			}
		}
	}
	return ""
}

var wellKnownHeaders = map[string]string{
	"rules_cc/cc/runfiles/runfiles.h": "@rules_cc//cc/runfiles",
}

func languageHeaders(name string) (pkg, target string, ok bool) {
	switch {
	case strings.HasPrefix(name, "caml/"):
		return "ocaml", "headers", true
	case name == "jni.h":
		return "java", "jni", true
	default:
		target, ok = capnprotoTarget(name)
		return "capnproto", target, ok
	}
}

func wellKnown(c *config.Config, includes []string) map[string]string {
	known := maps.Clone(wellKnownHeaders)
	for _, name := range includes {
		if pkg, target, found := languageHeaders(name); found {
			known[name] = common.RulesDxLabel(c, pkg, target).String()
		} else if library, ok := moduleLibrary(c, name); ok {
			known[name] = library
		}
	}
	return known
}

func isCudaLibraryHeader(name string) bool { return IsHeader(name) || IsCudaHeader(name) }

func generateRules(args language.GenerateArgs, kinds map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	owned := make(map[string]rule.KindInfo, len(kinds))
	for k, v := range kinds {
		_, cuda := cudaKinds[k]
		if _, indexOnly := indexOnlyKinds[k]; !cuda && !indexOnly && k != common.NodeAddonKind {
			owned[k] = v
		}
	}
	if args.Config != nil && common.IsErlangNifDir(args.Config, args.Rel) {
		return language.GenerateResult{}
	}
	args, _, joined := sourceRoots.Join(args, owned, languageName, rep)
	if !joined {
		return language.GenerateResult{}
	}
	parsed := lexCache{}
	addons := generateNapi(args, parsed, rep)
	res := generateCc(withoutFiles(args, addons.taken), owned, parsed, rep)
	res.Gen = append(res.Gen, addons.Gen...)
	res.Imports = append(res.Imports, addons.Imports...)
	res.Empty = append(res.Empty, addons.Empty...)
	args.OtherGen = slices.Concat(args.OtherGen, res.Gen)
	cuda := generateCuda(args, parsed, rep)
	res.Gen = append(res.Gen, cuda.Gen...)
	res.Imports = append(res.Imports, cuda.Imports...)
	res.Empty = append(res.Empty, cuda.Empty...)
	return res
}

func (l *ccLang) noteUndeclaredModules(args language.GenerateArgs) {
	if args.Config == nil || args.Config.ModuleToApparentName == nil {
		return
	}
	for _, name := range args.RegularFiles {
		if !isCudaLibraryHeader(name) && !IsSource(name) {
			continue
		}
		content, err := os.ReadFile(filepath.Join(args.Dir, name))
		if err != nil {
			continue
		}
		parsed := lex(content)
		for _, include := range slices.Concat(parsed.quoted, parsed.systemPaths()) {
			if _, noted := l.undeclared[include]; noted || comesFromTarget(args.Config, include) || len(modulesProviding(include)) == 0 {
				continue
			}
			if l.undeclared == nil {
				l.undeclared = make(map[string]string)
			}
			l.undeclared[include] = path.Join(args.Rel, name)
		}
	}
}

func (l *ccLang) providedIncludes(c *config.Config, ix *resolve.RuleIndex, names []string) []string {
	var out []string
	for _, name := range names {
		include, system := strings.CutPrefix(name, systemInclude)
		if len(ix.FindRulesByImportWithConfig(c, resolve.ImportSpec{Lang: languageName, Imp: include}, languageName)) == 0 {
			if system {
				l.noticeUndeclared("<" + include + ">")
				continue
			}
			l.noticeUndeclared(`"` + include + `"`)
		}
		if !slices.Contains(out, include) {
			out = append(out, include)
		}
	}
	return out
}

func (l *ccLang) noticeUndeclared(written string) {
	include := written[1 : len(written)-1]
	file, noted := l.undeclared[include]
	if !noted {
		return
	}
	modules := modulesProviding(include)
	common.NoticeSkippedFileOnce("module "+strings.Join(modules, " "), file, fmt.Sprintf(
		"includes %s from the Bazel module %s, which MODULE.bazel does not declare: run `dx add --apply bazel:%s <version>`",
		written, strings.Join(modules, " or "), modules[0]))
}

func setQtModules(file *rule.File, r *rule.Rule, parsed lexCache, contents map[string][]byte, standard ...string) error {
	modules, err := qtModules(parsed, contents)
	if err != nil {
		return err
	}
	if file != nil {
		if old, matchErr := merger.Match(file.Rules, r, ccKinds[r.Kind()], nil); matchErr == nil && old != nil {
			expr := old.Attr("modules")
			if _, literal := expr.(*build.ListExpr); literal {
				r.SetAttr("modules", withWrittenModules(modules, old.AttrStrings("modules")))
				return nil
			}
			if expr != nil {
				r.SetAttr("modules", expr)
				return nil
			}
			modules = common.UnionStrings(modules, standard)
		}
	}
	if !slices.Equal(modules, standard) {
		r.SetAttr("modules", modules)
	}
	return nil
}

func withWrittenModules(modules, written []string) []string {
	all := common.UnionStrings(modules, written)
	return slices.DeleteFunc(all, func(module string) bool {
		brought := module == "core" && len(all) > 1 || module == "test" && slices.Contains(all, "quick_test")
		return brought && !slices.Contains(written, module)
	})
}

func setMocHeaders(r *rule.Rule, parsed lexCache, contents map[string][]byte) {
	var hdrs, moc []string
	for _, h := range r.AttrStrings("hdrs") {
		if parsed.get(contents[h]).definesQtMeta() {
			moc = append(moc, h)
		} else {
			hdrs = append(hdrs, h)
		}
	}
	if len(moc) > 0 {
		r.SetAttr(mocHdrs, moc)
		if len(hdrs) > 0 {
			r.SetAttr("hdrs", hdrs)
		} else {
			r.DelAttr("hdrs")
		}
	}
}

const systemInclude = "<"

func optionalConditional(parsed lexCache, result language.GenerateResult) {
	required := make(map[string]bool)
	optional := make(map[string]bool)
	for _, l := range parsed {
		for name, conditional := range l.conditional {
			if conditional {
				optional[name] = true
			} else {
				required[name] = true
			}
		}
	}
	for i := range result.Imports {
		set, ok := result.Imports[i].(common.ImportSet)
		if !ok {
			continue
		}
		names := slices.DeleteFunc(slices.Clone(set.Names), func(name string) bool { return !optional[name] || required[name] })
		result.Imports[i] = set.WithOptional(names...)
	}
}

func (l lexed) resolvableIncludes(c *config.Config) []string {
	imports := slices.Clone(l.quoted)
	for _, inc := range l.systems {
		name := inc.Path
		if !comesFromTarget(c, name) {
			name = systemInclude + name
		}
		if !slices.Contains(l.quoted, inc.Path) && !slices.Contains(imports, name) {
			imports = append(imports, name)
		}
	}
	return imports
}

func comesFromTarget(c *config.Config, include string) bool {
	if _, _, ok := languageHeaders(include); ok || common.MappedByOverride(c, languageName, include) {
		return true
	}
	_, ok := moduleLibrary(c, include)
	return ok
}

func (l lexed) systemPaths() []string {
	paths := make([]string, 0, len(l.systems))
	for _, inc := range l.systems {
		paths = append(paths, inc.Path)
	}
	return paths
}

func libraryRule(kind, name string, sources, headers []string) *rule.Rule {
	r := rule.NewRule(kind, name)
	if len(sources) > 0 {
		r.SetAttr("srcs", sources)
	}
	if len(headers) > 0 {
		r.SetAttr("hdrs", headers)
	}
	return r
}

func generateCc(args language.GenerateArgs, kinds map[string]rule.KindInfo, parsed lexCache, rep common.Reporter) language.GenerateResult {
	qt, scanErr := findQtSources(args, parsed)
	if scanErr != nil {
		rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, scanErr)
	}
	dropGoneIncludeRoots(args)
	args.RegularFiles = withoutUnbuildableSources(args, parsed, rep)
	args.RegularFiles = withoutFuzzDrivers(args, parsed, rep)
	result := common.GenerateSingleDir(args, kinds, common.SingleDirSpec{
		LanguageName: languageName,
		LibraryKind:  LibraryKind,
		IsSource:     func(name string) bool { return IsSource(name) && !qt.isTest(name) },
		IsHeader:     func(name string) bool { return IsHeader(name) && !IsTestSource(name) },
		IsMainFile:   IsSource,
		DirName:      DirTargetName,
		DefinesMain: func(content []byte) bool {
			file := parsed.get(content)
			return file.fuzzes || file.runs() && (len(qt.mains) == 0 || !file.drivesTests())
		},
		MainRule: BinaryKind,
		ParseImports: func(content []byte) []string {
			_, imports, _ := expandTextual(args, parsed, content)
			return qt.withoutOutputs(imports)
		},
		Mentions: func(content []byte) []string { return parsed.get(content).systemPaths() },
		MakeRule: func(name string, sources []string, headers []string) *rule.Rule {
			return libraryRule(LibraryKind, name, sources, headers)
		},
		Extend: func(r *rule.Rule, _ []string, contents map[string][]byte) error {
			if androidAttrs(r, parsed, contents) {
				r.SetAttr("alwayslink", true)
			}
			setIncludeRoot(args, rep, r)
			setTextualHeaders(args, r, parsed, contents)
			setCompilerInputs(args, r, parsed, contents)
			if usesQt(parsed, contents) || common.ExistingRule(args.File, QtLibraryKind, r.Name()) != nil {
				r.SetKind(QtLibraryKind)
				qt.setMocSources(args, r)
				setMocHeaders(r, parsed, contents)
				if r.Attr(mocHdrs) == nil {
					setHeaderLanguage(r, parsed, contents)
				}
				return setQtModules(args.File, r, parsed, contents, "core")
			}
			setHeaderLanguage(r, parsed, contents)
			return nil
		},
		Binaries: &common.BinarySpec{
			AltKinds:  []string{QtBinaryKind, BenchKind, FuzzKind},
			Generated: common.GeneratedAndroidAttr,
			Companion: isTextual,
			Make: func(r *rule.Rule, existing common.ExistingBinary, src string, content []byte, _ common.ParsedSource) error {
				one := map[string][]byte{src: content}
				if !existing.Edited {
					androidAttrs(r, parsed, one)
				}
				if existing.Rule == nil {
					if file := parsed.get(content); file.fuzzes && !file.main {
						r.SetKind(FuzzKind)
					} else if file.benchmarks() {
						r.SetKind(BenchKind)
					} else if usesQt(parsed, one) {
						r.SetKind(QtBinaryKind)
					}
				}
				addIncludedSources(args, r, parsed, content)
				setListed(args, r, sourcesField, r.AttrStrings(sourcesField), common.NewEntries(args, ccKinds).Gone)
				if r.Kind() != QtBinaryKind {
					return nil
				}
				qt.setMocSources(args, r)
				return setQtModules(args.File, r, parsed, one, "core")
			},
		},
		Tests: &common.TestSpec{
			Kind:     TestKind,
			AltKinds: []string{QtTestKind},
			Make: func(name, src string, content []byte, _ common.ParsedSource) (*rule.Rule, error) {
				r, err := makeTest(args, name, src, content, parsed)
				if err == nil && !parsed.get(content).main && !parsed.get(content).definesQtTest() {
					r.SetPrivateAttr(needsMainKey, true)
				}
				if err == nil {
					addIncludedSources(args, r, parsed, content)
				}
				if err == nil && r.Kind() == QtTestKind {
					qt.setMocSources(args, r)
				}
				return r, err
			},
			IsSource: func(name string) bool { return IsSource(name) && (qt.isTest(name) || isGone(args, name)) },
			Name:     func(src string) (string, error) { return common.SnakeName(src, SupportedSrcExts) },
		},
		Stale: lostProgramSource(args),
		Wrap:  common.WrapImportSet,
	}, rep)
	optionalConditional(parsed, result)
	return result
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}

func withoutUnbuildableSources(args language.GenerateArgs, parsed lexCache, rep common.Reporter) []string {
	owners := common.FileOwners(args, ccKinds)
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool {
		if !IsSource(name) || len(owners.Of(name)) > 0 {
			return false
		}
		content, err := os.ReadFile(filepath.Join(args.Dir, name))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
			return false
		}
		reason := ""
		switch file := parsed.get(content); {
		case file.usesModules():
			reason = "it declares or imports a C++20 module, and rules_dx does not build C++ modules yet"
		case file.neverCompiles():
			reason = "every preprocessor branch in it is an #error, so it is a configure probe"
		default:
			return false
		}
		common.NoticeSkippedFile(path.Join(args.Rel, name), "is in no target: "+reason)
		return true
	})
}

func withoutFuzzDrivers(args language.GenerateArgs, parsed lexCache, rep common.Reporter) []string {
	files := map[string]lexed{}
	for _, name := range args.RegularFiles {
		if !IsSource(name) {
			continue
		}
		content, err := common.ReadOptional(filepath.Join(args.Dir, name))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "%s: %s: %v", languageName, args.Rel, err)
			continue
		}
		files[name] = parsed.get(content)
	}
	if !slices.ContainsFunc(slices.Collect(maps.Values(files)), func(file lexed) bool { return file.fuzzes }) {
		return args.RegularFiles
	}
	return slices.DeleteFunc(slices.Clone(args.RegularFiles), func(name string) bool {
		if !files[name].drivesFuzzer() {
			return false
		}
		common.NoticeSkippedFile(path.Join(args.Rel, name), "is in no target: it runs a fuzz harness without libFuzzer, and "+FuzzKind+" builds the harness with it")
		return true
	})
}

func isGone(args language.GenerateArgs, name string) bool {
	return !slices.Contains(args.RegularFiles, name) && !slices.Contains(args.GenFiles, name)
}

func dropGoneIncludeRoots(args language.GenerateArgs) {
	root := includeRoot(args.Rel)
	if args.File == nil || root == "" {
		return
	}
	entries := common.NewEntries(args, ccKinds)
	for _, r := range args.File.Rules {
		library := r.Kind() == LibraryKind || r.Kind() == QtLibraryKind
		if library && r.AttrString(stripIncludePrefix) == root && !rule.ShouldKeep(r.Attr(stripIncludePrefix)) &&
			entries.AllGone(r, headerAttrs, func(string) bool { return true }) {
			r.DelAttr(stripIncludePrefix)
		}
	}
}

func lostProgramSource(args language.GenerateArgs) func(*rule.Rule) bool {
	entries := common.NewEntries(args, ccKinds)
	return func(r *rule.Rule) bool {
		if !leafKinds[r.Kind()] || r.Kind() == common.NodeAddonKind {
			return false
		}
		named := slices.ContainsFunc(r.AttrStrings(sourcesField), func(src string) bool {
			if !IsSource(src) {
				return false
			}
			name, err := common.SnakeName(src, SupportedSrcExts)
			if r.Kind() == BinaryKind || r.Kind() == QtBinaryKind {
				return err == nil && (r.Name() == name || r.Name() == common.BinaryName(name))
			}
			return err == nil && r.Name() == name
		})
		return named && entries.AllGone(r, []string{sourcesField}, IsSource) && entries.Unedited(r)
	}
}
