package typescript

import (
	"path"
	"path/filepath"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var npmManifestFile = common.ManifestName("npm")

const (
	languageName = "typescript"
	libraryKind  = "typescript_library"
	testKind     = "typescript_test"
	binaryKind   = "typescript_binary"
	configKind   = "typescript_config"
	packageKind  = "npm_package"
	configName   = "tsconfig"
	tsconfigFile = "tsconfig.json"
	packageName  = "pkg"
)

var typescriptKinds = map[string]rule.KindInfo{
	libraryKind: libraryKindInfo(),
	testKind:    common.LibraryKindInfo("node_modules"),
	binaryKind:  common.LibraryKindInfo("main"),
	configKind:  configKindInfo(),
	packageKind: {
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"srcs": true},
	},
}

func configKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"src"},
		NonEmptyAttrs:  map[string]bool{"src": true},
		MergeableAttrs: map[string]bool{"src": true, "deps": true},
	}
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
		LanguageName: languageName,
		LibraryKind:  libraryKind,
		ExtraKinds:   []string{testKind, binaryKind, configKind, packageKind},
		Kinds:        typescriptKinds,
		DefsPackage:  "typescript:defs.bzl",
		KindDefs: map[string]string{
			packageKind: "@aspect_rules_js//npm:defs.bzl",
		},
		ImportAttr: "srcs",
		IsImportSource: func(src string) bool {
			return isSupported(src) || (common.IsAssetSource(src) && !IsDeclaration(src))
		},
		IsTestSource: func(src string) bool { return isSupported(src) && IsTestFile(src) },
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
		UnresolvedHint:      "add a local one-source library or declaration file, or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index)",
		External:            "npm",
		Generate:            generateRules,
	})}
}

func (l *typescriptLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	specs := l.SingleLang.Imports(c, r, f)
	if r.Kind() != libraryKind {
		return specs
	}
	seen := make(map[string]bool, len(specs))
	for _, spec := range specs {
		seen[spec.Imp] = true
	}
	pkg := ""
	if f != nil {
		pkg = f.Pkg
	}
	for _, src := range plainDeclarations(r) {
		imp := common.ModuleIdentity(pkg, ModuleName(src))
		if seen[imp] {
			continue
		}
		seen[imp] = true
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: imp})
	}
	return specs
}

func plainDeclarations(r *rule.Rule) []string {
	var out []string
	for _, src := range r.AttrStrings("declaration_srcs") {
		src = strings.TrimPrefix(src, ":")
		if src == "" || strings.ContainsAny(src, "/:") || !IsDeclaration(src) {
			continue
		}
		out = append(out, src)
	}
	return out
}

func ownedDeclarations(file *rule.File, other []*rule.Rule) map[string]bool {
	owned := make(map[string]bool)
	add := func(r *rule.Rule) {
		switch r.Kind() {
		case libraryKind, testKind:
		default:
			return
		}
		for _, decl := range plainDeclarations(r) {
			if name, err := TargetName(decl); err == nil && name == r.Name() {
				continue
			}
			owned[decl] = true
		}
	}
	if file != nil {
		for _, r := range file.Rules {
			add(r)
		}
	}
	for _, r := range other {
		add(r)
	}
	return owned
}

func isSupported(name string) bool {
	return !IsDeclaration(name) && common.HasExt(name, SupportedExts)
}

type plan struct {
	name  string
	src   string
	test  bool
	entry bool
	decl  bool
	refs  []common.ImportRef
}

func generateRules(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
	files, ok := common.WithoutQtTranslations(args, languageName, rep)
	if !ok {
		return language.GenerateResult{}
	}
	var sources []string
	for _, name := range files {
		if isSupported(name) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	var result language.GenerateResult
	if common.IsFile(args.Config, path.Join(args.Rel, tsconfigFile)) {
		parents, err := common.TSConfigParents(args.Config, args.Rel)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: read tsconfig.json: %v", args.Rel, err)
			return language.GenerateResult{}
		}
		cfg := newConfig()
		common.CarryAttr(args.File, cfg, "src")
		if len(parents) > 0 {
			cfg.SetAttr("deps", parents)
		}
		result.Gen = append(result.Gen, cfg)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if len(sources) == 0 {
		return mergeStale(args, result)
	}
	modules := make(map[string]bool, len(sources))
	for _, src := range sources {
		modules[ModuleName(src)] = true
	}
	owned := ownedDeclarations(args.File, args.OtherGen)
	var decls []string
	for _, name := range files {
		if IsDeclaration(name) && !modules[ModuleName(name)] && !owned[name] {
			decls = append(decls, name)
		}
	}
	sort.Strings(decls)

	var plans []plan
	all := append(append([]string(nil), sources...), decls...)
	for _, src := range all {
		content, err := common.ReadSource(filepath.Join(args.Dir, src))
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: read %s: %v", args.Rel, src, err)
			continue
		}
		name, err := TargetName(src)
		if err != nil {
			rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
			continue
		}
		p := plan{name: name, src: src, test: IsTestFile(src)}
		p.decl = IsDeclaration(src)
		p.entry = !p.test && !p.decl && IsEntryFile(src) && !strings.HasSuffix(src, ".tsx")
		p.refs = common.JSImportRefs(common.ParseSourceImportRefs(src, content, path.Join(args.Rel, path.Dir(src))))
		plans = append(plans, p)
	}
	if rep.Failed() {
		return language.GenerateResult{}
	}

	imported := importedEntries(args.Rel, plans)
	claimants := make([]Claimant, 0, len(plans)*2)
	for _, p := range plans {
		kind := libraryKind
		if p.test {
			kind = testKind
		}
		if !p.entry || imported[p.src] {
			claimants = append(claimants, Claimant{Name: p.name, Source: p.src, Kind: kind})
		}
		if p.entry {
			claimants = append(claimants, Claimant{Name: common.BinaryName(p.name), Source: p.src, Kind: binaryKind})
		}
	}
	if err := common.CheckClaims(args.File, args.OtherGen, claimants); err != nil {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: %v", args.Rel, err)
		return language.GenerateResult{}
	}

	plain := common.CustomRunnerTests(args.File, args.OtherGen, testKind, "jest")
	tsconfig := common.NearestTSConfig(args.Config, args.Rel)
	if tsconfig == "" && !allHaveTSConfig(args, plans) {
		rep.Fail(common.InPackage(args.Rel), "typescript: %s: no tsconfig.json here or above; add tsconfig.json at the repo root", args.Rel)
		return language.GenerateResult{}
	}
	var jest *common.JestSetup
	var libraries []string
	for _, p := range plans {
		if p.test {
			if plain[p.name] {
				continue
			}
			if jest == nil {
				var err error
				if jest, err = common.NewJestSetup(args.Config, args.Rel); err != nil {
					rep.Fail(common.InPackage(args.Rel), "typescript: %s: %s generates a jest test; %v", args.Rel, p.src, err)
					return language.GenerateResult{}
				}
			}
			r := rule.NewRule(testKind, p.name)
			common.SizeSmall(r)
			r.SetAttr("srcs", []string{p.src})
			setTSConfig(r, tsconfig)
			jest.Apply(r)
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(p.refs))
			continue
		}
		if p.entry {
			if !common.CoveredBinary(args.File, binaryKind, common.BinaryName(p.name), servesEntry(p.src)) && !common.HasOwnMain(args, typescriptKinds, common.ExistingRule(args.File, binaryKind, common.BinaryName(p.name)), IsEntryFile) {
				bin := rule.NewRule(binaryKind, common.BinaryName(p.name))
				bin.SetAttr("srcs", []string{p.src})
				bin.SetAttr("main", p.src)
				if tsconfig != "" {
					bin.SetAttr("tsconfig", tsconfig)
				}
				result.Gen = append(result.Gen, bin)
				result.Imports = append(result.Imports, common.WrapRefImportSet(p.refs))
			}
			if !imported[p.src] {
				continue
			}
		}
		r := rule.NewRule(libraryKind, p.name)
		if p.decl {
			r.SetAttr("declaration_srcs", []string{p.src})
		} else {
			r.SetAttr("srcs", []string{p.src})
			common.CarryAttr(args.File, r, "declaration_srcs")
		}
		setTSConfig(r, tsconfig)
		libraries = append(libraries, ":"+p.name)
		result.Gen = append(result.Gen, r)
		result.Imports = append(result.Imports, common.WrapRefImportSet(p.refs))
	}
	member, err := common.IsPnpmWorkspaceMember(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, languageName, err)
		return language.GenerateResult{}
	}
	if member {
		pkg := rule.NewRule(packageKind, packageName)
		pkg.SetAttr("srcs", append([]string{npmManifestFile}, libraries...))
		pkg.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, pkg)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	common.MarkFixtureTestonly(args, result.Gen...)
	return mergeStale(args, result)
}

func setTSConfig(r *rule.Rule, tsconfig string) {
	if tsconfig != "" {
		r.SetAttr("tsconfig", tsconfig)
	}
	r.SetAttr("declaration", true)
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
	common.CarryAttr(args.File, want, "deps")
	return common.SameAttrs(args.File, cfg, want)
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
	if target.Pkg != args.Rel {
		args.Rel, args.Dir = target.Pkg, filepath.Join(args.Config.RepoRoot, filepath.FromSlash(target.Pkg))
		args.File = common.BuildFile(args.Config, target.Pkg)
	}
	return configGoes(args)
}

func allHaveTSConfig(args language.GenerateArgs, plans []plan) bool {
	set := map[string]bool{}
	if args.File != nil {
		for _, r := range args.File.Rules {
			if r.Attr("tsconfig") != nil && !usesGoneConfig(args, r) {
				set[r.Name()] = true
			}
		}
	}
	for _, p := range plans {
		if !set[p.name] {
			return false
		}
	}
	return true
}

func servesEntry(entry string) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		main := r.AttrString("main")
		if main == "" {
			if srcs := r.AttrStrings("srcs"); len(srcs) == 1 {
				main = srcs[0]
			}
		}
		return main == entry
	}
}

func importedEntries(rel string, plans []plan) map[string]bool {
	roots := map[string]string{}
	for _, p := range plans {
		if p.entry {
			roots[common.ModuleIdentity(rel, ModuleName(p.src))] = p.src
		}
	}
	out := map[string]bool{}
	for _, p := range plans {
		for _, ref := range p.refs {
			if src, ok := roots[ref.Root]; ok && src != p.src {
				out[src] = true
			}
		}
	}
	return out
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	if tsconfig := common.NearestTSConfig(args.Config, args.Rel); tsconfig != "" && args.File != nil {
		for _, r := range args.File.Rules {
			if _, managed := typescriptKinds[r.Kind()]; !managed || !usesGoneConfig(args, r) {
				continue
			}
			if common.ExistingRule(&rule.File{Rules: result.Gen}, r.Kind(), r.Name()) != nil {
				r.DelAttr("tsconfig")
			} else {
				r.SetAttr("tsconfig", tsconfig)
			}
		}
	}
	result = common.DropPackageWithoutManifest(args, typescriptKinds, result, packageKind, packageName)
	return common.MergeStaleOwned(args, result, typescriptKinds, func(r *rule.Rule) bool {
		switch r.Kind() {
		case configKind:
			return r.Name() == configName && configGoes(args)
		case packageKind:
			return false
		case testKind:
			return r.AttrString("runner") == ""
		case binaryKind:
			return generatedBinary(r) && !common.HasOwnMain(args, typescriptKinds, r, IsEntryFile)
		}
		return true
	})
}

func generatedBinary(r *rule.Rule) bool {
	target, ok := strings.CutSuffix(r.Name(), common.BinaryName(""))
	if !ok || target == "" {
		return false
	}
	srcs := r.AttrStrings("srcs")
	return len(srcs) == 1 && (!IsEntryFile(srcs[0]) || ModuleName(srcs[0]) == target)
}

func init() { common.RegisterLanguage(NewLanguage) }
