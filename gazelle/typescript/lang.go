package typescript

import (
	"cmp"
	"maps"
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	languageName = "typescript"
	libraryKind  = "typescript_library"
	testKind     = "typescript_test"
	binaryKind   = "typescript_binary"
	configKind   = "typescript_config"
	packageKind  = common.NpmPackageKind
	configName   = "tsconfig"
	tsconfigFile = "tsconfig.json"
	packageName  = "pkg"
)

const ignoredDeprecations = "6.0"

var allKinds = func() map[string]rule.KindInfo {
	kinds := maps.Clone(typescriptKinds)
	maps.Copy(kinds, typesKinds)
	return kinds
}()

var typescriptKinds = map[string]rule.KindInfo{
	libraryKind:            common.WithData(libraryKindInfo()),
	testKind:               common.WithData(common.LibraryKindInfo("angular", "globals")),
	binaryKind:             binaryKindInfo(),
	configKind:             configKindInfo(),
	packageKind:            common.NpmPackageKindInfo(),
	common.NpmManifestKind: common.NpmManifestKindInfo(),
}

func configKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"src"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true, "deps": true, "types": true, "generated_types": true, "globals": true, "ignore_deprecations": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	info := common.WithData(common.LibraryKindInfo("main", "library"))
	info.NonEmptyAttrs["library"] = true
	info.SubstituteAttrs = map[string]bool{"library": true}
	return info
}

func libraryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true, "declaration_srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs":             true,
			"declaration_srcs": true,
			"deps":             true,
		},
		ResolveAttrs: map[string]bool{"deps": true},
	}
}

type typescriptLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language { return newLang() }

func newLang() *typescriptLang {
	return &typescriptLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    libraryKind,
		NpmPackageKind: packageKind,
		ExtraKinds:     []string{testKind, binaryKind, configKind, packageKind, common.NpmManifestKind, typesKind, typesSourcesKind},
		Kinds:          allKinds,
		DefsPackage:    "typescript:defs.bzl",
		KindDefs: map[string]string{
			packageKind:            "@aspect_rules_js//npm:defs.bzl",
			common.NpmManifestKind: "javascript:defs.bzl",
			typesKind:              "javascript:defs.bzl",
			typesSourcesKind:       "javascript:defs.bzl",
		},
		ImportAttr: "srcs",
		IsImportSource: func(src string) bool {
			return isSupported(src) || (common.IsAssetSource(src) && !IsDeclaration(src))
		},
		IsTestSource: func(src string) bool { return isSupported(src) && IsTestFile(src) },
		Places:       isSupported,
		Identity: func(src string) string {
			if isSupported(src) {
				return ModuleName(src)
			}
			return src
		},
		PathIdentity:        true,
		IsStdLib:            common.IsNodeBuiltin,
		Find:                common.JSFind(languageName),
		ConfigureExt:        common.ConfigureTSPathsExt,
		MissingExternalHint: common.NpmMissingHint,
		UnresolvedHint:      "add a local one-source library or declaration file, or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index, and also search JavaScript targets)",
		External:            "npm",
		Generate:            generateRules,
	})}
}

func (l *typescriptLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() == binaryKind || r.Kind() == testKind {
		for _, src := range common.LocalSources(f, r, "srcs") {
			if isSupported(src) && !IsTestFile(src) {
				specs = append(specs, resolve.ImportSpec{Lang: r.Kind(), Imp: common.ModuleIdentity(pkg, ModuleName(src))})
			}
		}
	}
	if r.Kind() != libraryKind {
		return specs
	}
	seen := make(map[string]bool, len(specs))
	for _, spec := range specs {
		seen[spec.Imp] = true
	}
	for _, src := range plainDeclarations(pkg, r) {
		imp := common.ModuleIdentity(pkg, ModuleName(src))
		if seen[imp] {
			continue
		}
		seen[imp] = true
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: imp})
	}
	return l.Indexed(r, f, specs)
}

func plainDeclarations(pkg string, r *rule.Rule) []string {
	var out []string
	for _, src := range r.AttrStrings("declaration_srcs") {
		src, _ = common.LocalSource(pkg, src)
		if src == "" || strings.ContainsAny(src, "/:") || !IsDeclaration(src) {
			continue
		}
		out = append(out, src)
	}
	return out
}

func ownedDeclarations(args language.GenerateArgs) map[string]bool {
	owned := make(map[string]bool)
	add := func(r *rule.Rule) {
		switch r.Kind() {
		case common.NodeAddonKind:
			for _, types := range r.AttrStrings("types") {
				if local, _ := common.LocalSource(args.Rel, types); local != "" {
					owned[local] = true
				}
			}
			return
		case libraryKind, testKind:
		default:
			return
		}
		for _, decl := range plainDeclarations(args.Rel, r) {
			if common.NamedByDx(args, decl, r.Name()) {
				continue
			}
			owned[decl] = true
		}
	}
	if args.File != nil {
		for _, r := range args.File.Rules {
			add(r)
		}
	}
	for _, r := range args.OtherGen {
		add(r)
	}
	return owned
}

func isSupported(name string) bool {
	return !IsDeclaration(name) && common.HasExt(name, SupportedExts)
}

var naming = common.JSNaming{
	Language:    languageName,
	LibraryKind: libraryKind,
	TestKind:    testKind,
	Exts:        SupportedExts,
	ModuleName:  ModuleName,
	IsTest:      IsTestFile,
	IsEntry:     IsEntryFile,
	Typed:       true,
	CanRun: func(src string) bool {
		return isSupported(src) && !IsTestFile(src) && !strings.HasSuffix(src, ".tsx")
	},
}

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args))
	files, ok := common.WithoutQtTranslations(args, languageName, rep)
	if !ok {
		return language.GenerateResult{}
	}
	project, inProject, projectErr := common.NearestTypesProject(args.Config, args.Rel)
	if projectErr != nil {
		common.FailManifest(rep, projectErr)
		return language.GenerateResult{}
	}
	if inProject {
		files = slices.DeleteFunc(slices.Clone(files), func(name string) bool { return project.Writes(args.Rel, name) })
	}
	var sources []string
	for _, name := range files {
		if isSupported(name) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	sources = naming.WithoutCompiled(args, sources)
	left := common.WithoutStale(args, typescriptKinds, staleRules(args))
	var result language.GenerateResult
	globalFiles, globalsErr := generateGlobals(args, &result, rep)
	if globalsErr != nil {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, globalsErr)
		return language.GenerateResult{}
	}
	if err := generateTypes(args, project, inProject, &result, rep); err != nil {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	if (!inProject || project.Dir != args.Rel) && common.IsFile(args.Config, path.Join(args.Rel, tsconfigFile)) {
		deps, err := common.TSConfigDeps(args.Config, args.Rel)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: read tsconfig.json: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		manifestDir, module, err := common.ModuleManifestDir(args.Config, args.Rel)
		if err != nil {
			common.FailManifest(rep, err)
			return language.GenerateResult{}
		}
		manifest := label.New("", manifestDir, common.PackageJSONName).Rel("", args.Rel).String()
		if module && !slices.Contains(deps, manifest) {
			deps = append(deps, manifest)
		}
		source, err := common.TSConfigSource(args.Config, args.Rel)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: read tsconfig.json: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		deps = slices.DeleteFunc(deps, func(dep string) bool { return strings.TrimPrefix(dep, ":") == source })
		cfg := newConfig()
		if existing := common.ExistingRule(args.File, configKind, configName); existing != nil && existing.AttrString("src") != tsconfigFile &&
			(common.KeptAttr(existing, "src") || !common.NewEntries(args, typescriptKinds).Gone(existing.AttrString("src"))) {
			common.CarryAttr(args.File, cfg, "src")
		}
		if cfg.AttrString("src") == tsconfigFile {
			cfg.SetAttr("src", source)
		}
		var globals globalTypes
		if !inProject {
			globals, err = projectGlobals(args.Config, args.Rel, rep)
			if err != nil {
				rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
				return language.GenerateResult{}
			}
		}
		if len(globals.deps) > 0 {
			visible, visibleErr := visibleTypesDeps(args.Config, args.Rel)
			if visibleErr != nil {
				common.FailManifest(rep, visibleErr)
				return language.GenerateResult{}
			}
			globals.deps = append(globals.deps, visible...)
		}
		for _, dep := range globals.deps {
			if !slices.Contains(deps, dep) {
				deps = append(deps, dep)
			}
		}
		if len(deps) > 0 {
			cfg.SetAttr("deps", deps)
		}
		types := common.AmbientTSTypes(args.Config)
		if len(globals.labels) > 0 {
			cfg.SetAttr("globals", globals.labels)
			if len(types) == 0 {
				types = common.TSTypeNames(args.Config)
			}
		}
		if len(types) > 0 {
			cfg.SetAttr("types", types)
		}
		lock, typeScript5, err := common.LockedTypeScript5(args.Config, args.Rel)
		if err != nil {
			common.FailManifest(rep, err)
			return language.GenerateResult{}
		}
		if typeScript5 {
			cfg.SetAttr("ignore_deprecations", ignoredDeprecations)
			common.NoticeAcceptedDeprecations(lock, ignoredDeprecations)
		}
		result.Gen = append(result.Gen, cfg)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if err := generateSpecConfig(args, &result); err != nil {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}
	if len(sources) == 0 && len(globalFiles) == 0 {
		return mergeStale(args, result, nil)
	}
	modules := make(map[string]bool, len(sources))
	for _, src := range sources {
		modules[ModuleName(src)] = true
	}
	owned := ownedDeclarations(args)
	var decls []string
	for _, name := range files {
		if IsDeclaration(name) && !modules[ModuleName(name)] && !owned[name] && (len(sources) > 0 || slices.Contains(globalFiles, name)) {
			decls = append(decls, name)
		}
	}
	sort.Strings(decls)

	missing, manifest, uninstalledErr := common.UninstalledNpmDependency(args.Config, args.Rel)
	if uninstalledErr != nil {
		common.FailManifest(rep, uninstalledErr)
		return language.GenerateResult{}
	}
	if missing != "" {
		for _, src := range sources {
			common.NoticeSkippedFile(path.Join(args.Rel, src), "gets no generated TypeScript rule: "+manifest+" declares \""+missing+"\", which no lock installs; add its folder to the pnpm workspace")
		}
		return mergeStale(args, result, nil)
	}

	if common.NoticeRunByDeno(args.Config, args.Rel, append(sources, decls...)) {
		return mergeStale(args, result, nil)
	}

	plans := common.ReadJSSources(args, naming, append(sources, decls...), rep)
	if rep.Failed() {
		return language.GenerateResult{}
	}

	tsconfig := common.NearestTSConfig(args.Config, args.Rel)
	modes, modesErr := common.NearestTSModes(args.Config, args.Rel)
	if modesErr != nil {
		rep.Fail(common.InPackage(args.Rel), "%v", modesErr)
		return language.GenerateResult{}
	}
	imported := importedEntries(args.Rel, plans)
	keepsLibrary := make(map[string]bool)
	runs, yielded, dropped := make(map[string]bool), make(map[string]bool), make(map[string]bool)
	holders := make(map[string]*rule.Rule)
	owners := common.FileOwners(args, typescriptKinds)
	plans = naming.WithoutOtherTargets(owners, plans)
	naming.FindHolders(args, owners, plans)
	for _, p := range plans {
		if owners.Hidden(p.Src, naming.Kind(p), p.Name) {
			dropped[p.Src] = true
			continue
		}
		if p.Test || IsDeclaration(p.Src) {
			continue
		}
		libraries, _ := owners.Names(p.Src, libraryKind)
		binary, own := common.BinaryName(p.Name), manages(args.File, p)
		// Why: two targets of one package cannot both compile the file.
		if slices.ContainsFunc(owners.Of(p.Src), func(o common.Owner) bool {
			if !o.Ours() || o.Attr != "srcs" || o.Kind != binaryKind && o.Kind != testKind {
				return false
			}
			if o.Kind == testKind {
				return true
			}
			r := common.ExistingRule(left.File, binaryKind, o.Name)
			return o.Name == "" || r != nil && (!p.Entry || o.Name != binary || !own(r))
		}) {
			keepsLibrary[p.Src] = len(libraries) > 0
			continue
		}
		keepsLibrary[p.Src] = true
		if !p.Entry || common.CoveredBinary(left, typescriptKinds, binaryKind, binary, p.Src) {
			continue
		}
		holder, covered := common.JSBinaryHolder(left, binaryKind, binary, p.Src, own)
		if covered {
			continue
		}
		runs[p.Src], holders[p.Src] = true, holder
		if IsEntryFile(p.Src) {
			keepsLibrary[p.Src] = (p.Held || p.Exports || imported[p.Src]) && !compilesItsOwnWay(args, common.ExistingRule(args.File, binaryKind, binary), tsconfig)
		}
	}
	naming.JoinCycles(args, plans, func(p common.JSSource) bool {
		return !p.Test && !IsDeclaration(p.Src) && keepsLibrary[p.Src] && !dropped[p.Src]
	})
	claim := func() []Claimant {
		claimants := make([]Claimant, 0, len(plans)*2)
		for _, p := range plans {
			library := Claimant{Name: p.Name, Source: p.Src, Kind: naming.Kind(p)}
			if yielded[p.Src] && !keepsLibrary[p.Src] {
				library.Source, library.Sole = path.Join(args.Rel, p.Src), true
				library.Yield = func() { dropped[p.Src] = true }
			}
			if (p.Test || IsDeclaration(p.Src) || keepsLibrary[p.Src] || yielded[p.Src]) && !dropped[p.Src] && !p.Held && !p.Joined {
				claimants = append(claimants, library)
			}
			if runs[p.Src] {
				binary := common.BinaryName(p.Name)
				claimants = append(claimants, Claimant{Name: binary, Source: path.Join(args.Rel, p.Src), Kind: binaryKind, Holder: holders[p.Src], Yield: func() {
					runs[p.Src], yielded[p.Src] = false, true
				}})
			}
		}
		return common.YieldClaims(left, languageName, claimants)
	}
	var claimants []Claimant
	// Why: an entry without a binary becomes a library, whose name can be taken too.
	for before := -1; before < len(yielded); {
		before = len(yielded)
		claimants = claim()
	}
	if err := common.CheckClaims(left.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}

	compiled := slices.DeleteFunc(slices.Clone(plans), func(p common.JSSource) bool {
		return dropped[p.Src] || !p.Test && !IsDeclaration(p.Src) && !keepsLibrary[p.Src] && !runs[p.Src] && !yielded[p.Src]
	})
	if tsconfig == "" && !hasDefaultConfig(args) && !allHaveTSConfig(args, compiled) {
		if inTypeScriptProject(args) {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: no tsconfig.json here or above; add tsconfig.json at the repo root", args.Rel)
		} else {
			for _, p := range compiled {
				common.NoticeSkippedFile(path.Join(args.Rel, p.Src), "is in no target: no package.json or tsconfig.json here or above; add tsconfig.json at the repo root to build it")
			}
		}
		return language.GenerateResult{}
	}
	tests := common.NewJSTests(args, naming)
	var libraries []string
	for _, p := range plans {
		if dropped[p.Src] {
			continue
		}
		if p.Test {
			if p.Held || tests.HasCustomRunner(p) {
				continue
			}
			r, refs, err := tests.Rule(p)
			if err != nil {
				common.FailManifest(rep, err)
				return language.GenerateResult{}
			}
			if r == nil {
				continue
			}
			if err = dropSpecSettings(args, r, p); err != nil {
				rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
				return language.GenerateResult{}
			}
			setTSConfig(args, r, tsconfig, modes)
			refs, err = applySpecSetup(args, r, p, refs)
			if err != nil {
				rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
				return language.GenerateResult{}
			}
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(refs))
			continue
		}
		if runs[p.Src] {
			bin := rule.NewRule(binaryKind, common.BinaryName(p.Name))
			bin.SetAttr("main", p.Src)
			refs := p.Refs
			if keepsLibrary[p.Src] {
				if p.Tie != nil {
					rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, p.Tie)
					return language.GenerateResult{}
				}
				bin.SetAttr("library", ":"+p.Library)
				refs = nil
				dropCompileSettings(args.File, bin)
			} else {
				bin.SetAttr("srcs", []string{p.Src})
				setTSConfig(args, bin, tsconfig, modes)
			}
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(refs))
		}
		if !IsDeclaration(p.Src) && !keepsLibrary[p.Src] && !yielded[p.Src] {
			continue
		}
		libraries = append(libraries, p.Libraries...)
		if p.Held || p.Joined {
			continue
		}
		r := rule.NewRule(libraryKind, p.Name)
		if IsDeclaration(p.Src) {
			r.SetAttr("declaration_srcs", []string{p.Src})
		} else {
			r.SetAttr("srcs", p.LibrarySources())
			common.CarryAttr(args.File, r, "declaration_srcs")
		}
		setTSConfig(args, r, tsconfig, modes)
		if runs[p.Src] {
			common.MarkProgramLibrary(r)
		}
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(withoutBuilt(args, r, p.LibraryRefs())))
	}
	packaged, err := common.IsPnpmPackage(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	if packaged && len(sources) > 0 {
		result = common.AddNpmPackage(result, packageKind, packageName, libraries)
		if result, err = common.CompileNpmManifest(args, result); err != nil {
			common.FailManifest(rep, err)
			return language.GenerateResult{}
		}
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	common.CarryData(args.File, result.Gen, libraryKind, testKind, binaryKind)
	return mergeStale(args, result, tests.Left())
}

func withoutBuilt(args language.GenerateArgs, r *rule.Rule, refs []common.ImportRef) []common.ImportRef {
	if args.File == nil {
		return refs
	}
	built := make(map[string]bool)
	for _, src := range r.AttrStrings("declaration_srcs") {
		name, local := common.LocalSource(args.Rel, src)
		i := slices.IndexFunc(args.File.Rules, func(maker *rule.Rule) bool { return maker.Name() == name })
		if !local || i < 0 {
			continue
		}
		maker := args.File.Rules[i]
		for _, out := range append(maker.AttrStrings("outs"), maker.AttrString("out")) {
			if IsDeclaration(out) {
				built[common.ModuleIdentity(args.Rel, ModuleName(out))] = true
			}
		}
	}
	return slices.DeleteFunc(slices.Clone(refs), func(ref common.ImportRef) bool { return ref.Relative && built[ref.Root] })
}

func compilesItsOwnWay(args language.GenerateArgs, r *rule.Rule, tsconfig string) bool {
	if r == nil || r.Attr("srcs") == nil {
		return false
	}
	return common.KeptAttr(r, "srcs") || slices.ContainsFunc([]string{"extends", "transpiler", "declaration", "tsconfig"}, func(attr string) bool {
		if r.Attr(attr) == nil || common.OmittedDefault(r, attr) {
			return false
		}
		return attr != "tsconfig" || common.KeptAttr(r, attr) || !usesGoneConfig(args, r) && !sameConfig(args, r.AttrString(attr), tsconfig)
	})
}

func sameConfig(args language.GenerateArgs, written, generated string) bool {
	from := label.New(args.Config.RepoName, args.Rel, "")
	return written != "" && common.CanonicalLabel(from, written) == common.CanonicalLabel(from, cmp.Or(generated, common.RootTSConfig))
}

func dropCompileSettings(file *rule.File, bin *rule.Rule) {
	if existing := common.ExistingRule(file, bin.Kind(), bin.Name()); existing != nil {
		existing.DelAttr("tsconfig")
		existing.DelAttr("declaration")
		existing.DelAttr("isolated_typecheck")
	}
}

func setTSConfig(args language.GenerateArgs, r *rule.Rule, tsconfig string, modes common.TSModes) {
	existing := common.ExistingRule(args.File, r.Kind(), r.Name())
	if tsconfig != "" && tsconfig != common.RootTSConfig && (existing == nil || !extendsOnly(existing)) {
		r.SetAttr("tsconfig", tsconfig)
	}
	if tsconfig == "" || existing != nil && hasOwnConfig(args, existing, tsconfig) {
		return
	}
	if !modes.IsolatedDeclarations && (existing == nil || existing.Attr("isolated_typecheck") == nil) {
		r.SetAttr("isolated_typecheck", false)
	}
	if modes.PreserveJSX && slices.ContainsFunc(r.AttrStrings("srcs"), func(src string) bool { return strings.HasSuffix(src, ".tsx") }) && (existing == nil || existing.Attr("preserve_jsx") == nil) {
		r.SetAttr("preserve_jsx", true)
	}
}

func hasOwnConfig(args language.GenerateArgs, r *rule.Rule, tsconfig string) bool {
	written := r.Attr("tsconfig")
	return r.Attr("extends") != nil || written != nil && !usesGoneConfig(args, r) && !sameConfig(args, r.AttrString("tsconfig"), tsconfig)
}

func extendsOnly(r *rule.Rule) bool {
	return r.Attr("extends") != nil && r.Attr("tsconfig") == nil
}

func generateSpecConfig(args language.GenerateArgs, result *language.GenerateResult) error {
	setup, err := common.NearestSpecSetup(args.Config, args.Rel)
	if err != nil || setup.Config == "" || setup.Dir != args.Rel {
		return err
	}
	deps, err := common.TSConfigDepsOf(args.Config, args.Rel, setup.Config)
	if err != nil {
		return err
	}
	cfg := rule.NewRule(configKind, common.SpecConfigName)
	cfg.SetAttr("src", setup.Config)
	cfg.SetAttr("visibility", []string{"//visibility:public"})
	if len(deps) > 0 {
		cfg.SetAttr("deps", deps)
	}
	lock, typeScript5, err := common.LockedTypeScript5(args.Config, args.Rel)
	if err != nil {
		return err
	}
	if typeScript5 {
		cfg.SetAttr("ignore_deprecations", ignoredDeprecations)
		common.NoticeAcceptedDeprecations(lock, ignoredDeprecations)
	}
	result.Gen = append(result.Gen, cfg)
	result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	return nil
}

var angularTestPackages = []string{"@angular/common", "@angular/compiler", "@angular/compiler-cli", "@angular/core", "@angular/platform-browser", "typescript", "zone.js"}

func applySpecSetup(args language.GenerateArgs, r *rule.Rule, source common.JSSource, refs []common.ImportRef) ([]common.ImportRef, error) {
	if r.AttrString("runner") != "vitest" {
		return refs, nil
	}
	setup, err := common.NearestSpecSetup(args.Config, args.Rel)
	if err != nil {
		return nil, err
	}
	covered, err := setup.Covers(args.Config, path.Join(args.Rel, source.Src))
	if err != nil {
		return nil, err
	}
	switch {
	case setup.Angular:
		r.SetAttr("angular", true)
		refs = common.WithOptionalRefs(refs, angularTestPackages)
	case covered:
		r.SetAttr("globals", true)
	}
	if covered && setup.Config != "" {
		existing := common.ExistingRule(args.File, r.Kind(), r.Name())
		config := label.New("", setup.Dir, common.SpecConfigName).Rel("", args.Rel).String()
		if existing == nil || existing.Attr("tsconfig") == nil && existing.Attr("extends") == nil || existing.AttrString("tsconfig") == config {
			r.SetAttr("tsconfig", config)
			r.SetAttr("isolated_typecheck", false)
		}
	}
	return refs, nil
}

func dropSpecSettings(args language.GenerateArgs, r *rule.Rule, source common.JSSource) error {
	existing := common.ExistingRule(args.File, r.Kind(), r.Name())
	if existing == nil {
		return nil
	}
	setup, err := common.NearestSpecSetup(args.Config, args.Rel)
	if err != nil {
		return err
	}
	covered, err := setup.Covers(args.Config, path.Join(args.Rel, source.Src))
	if err != nil {
		return err
	}
	drop := func(attr string) {
		if existing.Attr(attr) != nil && !common.KeptAttr(existing, attr) {
			existing.DelAttr(attr)
		}
	}
	if !setup.Angular {
		drop("angular")
	}
	if setup.Angular || !covered {
		drop("globals")
	}
	if (!covered || setup.Config == "") && strings.HasSuffix(existing.AttrString("tsconfig"), ":"+common.SpecConfigName) {
		drop("tsconfig")
		drop("isolated_typecheck")
	}
	return nil
}

func newConfig() *rule.Rule {
	cfg := rule.NewRule(configKind, configName)
	cfg.SetAttr("src", tsconfigFile)
	cfg.SetAttr("visibility", []string{"//visibility:public"})
	return cfg
}

func configGoes(args language.GenerateArgs) bool {
	cfg := common.ExistingRule(args.File, configKind, configName)
	if cfg == nil || common.Excluded(args.Config, path.Join(args.Rel, tsconfigFile)) || !common.NewEntries(args, typescriptKinds).Gone(tsconfigFile) {
		return false
	}
	want := newConfig()
	common.CarryAttr(args.File, want, "src")
	common.CarryAttr(args.File, want, "deps")
	common.CarryAttr(args.File, want, "types")
	common.CarryAttr(args.File, want, "globals")
	common.CarryAttr(args.File, want, "ignore_deprecations")
	return common.SameAttrs(args.File, cfg, want)
}

func specConfigGoes(args language.GenerateArgs, r *rule.Rule) bool {
	src := r.AttrString("src")
	return src != "" && !common.Excluded(args.Config, path.Join(args.Rel, src)) && common.NewEntries(args, typescriptKinds).Gone(src)
}

func usesGoneConfig(args language.GenerateArgs, r *rule.Rule) bool {
	config := r.AttrString("tsconfig")
	if config == "" || common.KeptAttr(r, "tsconfig") {
		return false
	}
	target := common.CanonicalLabel(label.New(args.Config.RepoName, args.Rel, ""), config)
	if target.Repo != "" || target.Name != configName || common.IsFile(args.Config, path.Join(target.Pkg, tsconfigFile)) {
		return false
	}
	return common.MissingPackage(args.Config, label.New(args.Config.RepoName, args.Rel, ""), config) || configGoes(inPackage(args, target.Pkg))
}

func inPackage(args language.GenerateArgs, pkg string) language.GenerateArgs {
	if pkg != args.Rel {
		args.Rel, args.Dir = pkg, filepath.Join(args.Config.RepoRoot, filepath.FromSlash(pkg))
		args.File = common.BuildFile(args.Config, pkg)
	}
	return args
}

func hasDefaultConfig(args language.GenerateArgs) bool {
	root := inPackage(args, "")
	if root.File == nil || configGoes(root) {
		return false
	}
	return slices.ContainsFunc(root.File.Rules, func(r *rule.Rule) bool { return r.Name() == configName })
}

func inTypeScriptProject(args language.GenerateArgs) bool {
	if _, ok := common.NearestDir(args.Config, args.Rel, "package.json"); ok {
		return true
	}
	typed := func(r *rule.Rule) bool { _, ok := typescriptKinds[r.Kind()]; return ok || r.Kind() == configKind }
	return slices.ContainsFunc([]*rule.File{args.File, inPackage(args, "").File}, func(f *rule.File) bool {
		return f != nil && slices.ContainsFunc(f.Rules, typed)
	})
}

func allHaveTSConfig(args language.GenerateArgs, plans []common.JSSource) bool {
	set := map[string]bool{}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if extendsOnly(r) || r.Attr("tsconfig") != nil && !usesGoneConfig(args, r) {
				set[r.Name()] = true
			}
		}
	}
	for _, p := range plans {
		if !p.Held && !set[p.Name] {
			return false
		}
	}
	return true
}

func importedEntries(rel string, plans []common.JSSource) map[string]bool {
	roots := map[string]string{}
	for _, p := range plans {
		if p.Entry {
			roots[common.ModuleIdentity(rel, ModuleName(p.Src))] = p.Src
		}
	}
	out := map[string]bool{}
	for _, p := range plans {
		for _, ref := range p.Refs {
			if src, ok := roots[ref.Root]; ok && src != p.Src {
				out[src] = true
			}
		}
	}
	return out
}

func manages(file *rule.File, p common.JSSource) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		if !common.RunsMain(file, r, p.Src) {
			return false
		}
		if r.Attr("library") != nil {
			return r.Attr("srcs") == nil && common.IsLibraryLabel(file, libraryKind, p, r.AttrString("library"))
		}
		return IsEntryFile(p.Src) && (r.Attr("srcs") == nil || slices.Equal(r.AttrStrings("srcs"), []string{p.Src}))
	}
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult, left map[string]bool) language.GenerateResult {
	if tsconfig := common.NearestTSConfig(args.Config, args.Rel); tsconfig != "" && args.File != nil {
		for _, r := range args.File.Rules {
			if _, managed := typescriptKinds[r.Kind()]; !managed || !usesGoneConfig(args, r) {
				continue
			}
			r.DelAttr("tsconfig")
			if tsconfig != common.RootTSConfig && !extendsOnly(r) && common.ExistingRule(&rule.File{Rules: result.Gen}, r.Kind(), r.Name()) == nil {
				r.SetAttr("tsconfig", tsconfig)
			}
		}
	}
	result = common.DropPackageWithoutManifest(args, typescriptKinds, result, packageKind, packageName)
	stale := staleRules(args)
	return common.MergeStaleOwned(args, result, typescriptKinds, func(r *rule.Rule) bool { return !(r.Kind() == testKind && left[r.Name()]) && stale(r) })
}

func staleRules(args language.GenerateArgs) func(*rule.Rule) bool {
	lost := common.LostProgram(args, typescriptKinds)
	return func(r *rule.Rule) bool {
		switch r.Kind() {
		case configKind:
			return r.Name() == configName && configGoes(args) || r.Name() == common.SpecConfigName && specConfigGoes(args, r)
		case packageKind, common.NpmManifestKind:
			return false
		case libraryKind:
			return naming.LostLibrary(args, r)
		case testKind:
			return naming.LostTest(args, r)
		case binaryKind:
			return lost(r)
		}
		return true
	}
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterStaleScripts(languageName, common.StaleRules{Kinds: typescriptKinds, Owns: staleRules})
}
