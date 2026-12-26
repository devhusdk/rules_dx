package javascript

import (
	"path"
	"path/filepath"
	"slices"
	"sort"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common"
)

var (
	npmManifestFile = common.ManifestName("npm")
	npmLockFile     = common.LockName("npm")
)

const (
	languageName    = "javascript"
	libraryKind     = "javascript_library"
	testKind        = "javascript_test"
	binaryKind      = "javascript_binary"
	linkKind        = "npm_link_all_packages"
	linkName        = "node_modules"
	packageKind     = "npm_package"
	packageJSONName = "package_json"
	packageName     = "pkg"
)

var linkDefs = "@" + common.HubName("npm") + "//:defs.bzl"

var javascriptKinds = map[string]rule.KindInfo{
	libraryKind: common.LibraryKindInfo(),
	testKind:    testKindInfo(),
	binaryKind:  binaryKindInfo(),
	linkKind:    {NonEmptyAttrs: map[string]bool{}},
	packageKind: {
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"srcs": true},
	},
}

func testKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:    []string{"srcs"},
		NonEmptyAttrs: map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{
			"srcs": true,
			"data": true,
		},
		ResolveAttrs: map[string]bool{"data": true},
	}
}

func binaryKindInfo() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:      []string{"main"},
		NonEmptyAttrs:   map[string]bool{"data": true},
		SubstituteAttrs: map[string]bool{"data": true},
		MergeableAttrs:  map[string]bool{"data": true, "main": true},
		ResolveAttrs:    map[string]bool{"data": true},
	}
}

func NewLanguage() language.Language { return newLang() }

func newLang() *common.SingleLang {
	known := syncStateFiles{}
	return common.NewSingleLang(common.SingleLangSpec{
		LanguageName: languageName,
		LibraryKind:  libraryKind,
		ExtraKinds:   []string{testKind, binaryKind, linkKind, packageKind},
		KindDefs: map[string]string{
			linkKind:    linkDefs,
			packageKind: "@aspect_rules_js//npm:defs.bzl",
		},
		Kinds:       javascriptKinds,
		DefsPackage: "javascript:defs.bzl",
		ImportAttr:  "srcs",
		IsImportSource: func(src string) bool {
			return common.HasExt(src, SupportedExts) || common.IsAssetSource(src)
		},
		Places: func(src string) bool { return common.HasExt(src, SupportedExts) },
		Identity: func(src string) string {
			if common.HasExt(src, SupportedExts) {
				return ModuleName(src)
			}
			return src
		},
		PathIdentity:        true,
		IsStdLib:            common.IsNodeBuiltin,
		Find:                common.JSFind(languageName),
		ConfigureExt:        configureExt,
		MissingExternalHint: common.NpmMissingHint,
		UnresolvedHint:      "add a local one-source library or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index)",
		External:            "npm",
		Generate: func(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return generateRules(args, known, rep)
		},
	})
}

const npmHubKey = "javascript:npm_hub"

func configureExt(c *config.Config, rel string, f *rule.File, rep common.Reporter) {
	common.ConfigureTSPathsExt(c, rel, f, rep)
	if locked, err := common.HasManifest(c, path.Join(rel, npmLockFile)); !locked {
		if err != nil {
			common.FailManifest(rep, err)
		}
		return
	}
	ours := c.Exts[npmHubKey] == true
	if _, set := c.KindMap[linkKind]; set && !ours {
		return
	}
	hub := common.NpmHub(c.RepoRoot, path.Join(rel, npmLockFile))
	if hub == common.HubName("npm") {
		if ours {
			delete(c.KindMap, linkKind)
			c.Exts[npmHubKey] = false
		}
		return
	}
	if c.KindMap == nil {
		c.KindMap = map[string]config.MappedKind{}
	}
	c.KindMap[linkKind] = config.MappedKind{FromKind: linkKind, KindName: linkKind, KindLoad: "@" + hub + "//:defs.bzl"}
	c.Exts[npmHubKey] = true
}

var naming = common.JSNaming{
	Language:    languageName,
	LibraryKind: libraryKind,
	TestKind:    testKind,
	Exts:        SupportedExts,
	ModuleName:  ModuleName,
	TargetName:  TargetName,
	IsTest:      IsTestFile,
	IsEntry:     IsEntryFile,
	CanRun:      func(src string) bool { return common.HasExt(src, SupportedExts) && !IsTestFile(src) },
}

const syncState = ".cache/dx/"

type syncStateFiles map[string]bool

func (known syncStateFiles) extended(c *config.Config, file string, refs []common.ImportRef) (bool, error) {
	seen := map[string]bool{}
	found, err := known.search(c, file, refs, seen)
	if err != nil || found {
		return found, err
	}
	known.settle(c, seen)
	return false, nil
}

// Why: only a search that found nothing has read every import of these files, also through a cycle.
func (known syncStateFiles) settle(c *config.Config, seen map[string]bool) {
	for file := range seen {
		known[filepath.Join(c.RepoRoot, filepath.FromSlash(file))] = false
	}
}

func (known syncStateFiles) placeable(c *config.Config, refs []common.ImportRef) ([]common.ImportRef, error) {
	var out []common.ImportRef
	for _, ref := range refs {
		if ref.Relative && strings.HasPrefix(ref.Root, syncState) {
			continue
		}
		seen := map[string]bool{}
		reaches, err := known.reached(c, ref, seen)
		if err != nil {
			return nil, err
		}
		if !reaches {
			known.settle(c, seen)
		}
		ref.Optional = ref.Optional || reaches
		out = append(out, ref)
	}
	return out, nil
}

func (known syncStateFiles) search(c *config.Config, file string, refs []common.ImportRef, seen map[string]bool) (bool, error) {
	seen[file] = true
	for _, ref := range refs {
		found, err := known.reached(c, ref, seen)
		if err != nil {
			return false, err
		}
		if found {
			known[filepath.Join(c.RepoRoot, filepath.FromSlash(file))] = true
			return true, nil
		}
	}
	return false, nil
}

func (known syncStateFiles) reached(c *config.Config, ref common.ImportRef, seen map[string]bool) (bool, error) {
	if !ref.Relative {
		return false, nil
	}
	if strings.HasPrefix(ref.Root, syncState) {
		return true, nil
	}
	for _, next := range importedFiles(c, ref) {
		if seen[next] {
			continue
		}
		if found, err := known.reads(c, next, seen); err != nil || found {
			return found, err
		}
	}
	return false, nil
}

func (known syncStateFiles) reads(c *config.Config, file string, seen map[string]bool) (bool, error) {
	full := filepath.Join(c.RepoRoot, filepath.FromSlash(file))
	if extends, ok := known[full]; ok {
		return extends, nil
	}
	content, err := common.ReadSource(full)
	if err != nil {
		return false, err
	}
	return known.search(c, file, common.ParseImportRefs(content, path.Dir(file)), seen)
}

func importedFiles(c *config.Config, ref common.ImportRef) []string {
	if exact := ref.Root + ref.ModuleExt; ref.ModuleExt != "" && common.IsFile(c, exact) {
		return []string{exact}
	}
	for _, name := range common.ModuleNames(ref.Root) {
		var files []string
		for _, ext := range SupportedExts {
			if common.IsFile(c, name+ext) {
				files = append(files, name+ext)
			}
		}
		if len(files) > 0 {
			return files
		}
	}
	return nil
}

func generateRules(args language.GenerateArgs, known syncStateFiles, rep common.Reporter) language.GenerateResult {
	rep.Adopt(adoption(args, known, rep))
	var sources []string
	for _, name := range args.RegularFiles {
		if common.HasExt(name, SupportedExts) {
			sources = append(sources, name)
		}
	}
	sort.Strings(sources)
	left := common.WithoutStale(args, javascriptKinds, staleRules(args))
	var result language.GenerateResult
	member, err := common.IsPnpmWorkspaceMember(args.Config, args.Rel)
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	locked, err := common.HasManifest(args.Config, path.Join(args.Rel, npmLockFile))
	if err != nil {
		common.FailManifest(rep, err)
		return language.GenerateResult{}
	}
	if locked || member {
		link := rule.NewRule(linkKind, linkName)
		result.Gen = append(result.Gen, link)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if args.Rel == "" && common.IsFile(args.Config, npmManifestFile) {
		pj := rule.NewRule(libraryKind, packageJSONName)
		pj.SetAttr("srcs", []string{npmManifestFile})
		pj.SetAttr("visibility", []string{"//visibility:public"})
		result.Gen = append(result.Gen, pj)
		result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
	}
	if member {
		files, ok := common.WithoutQtTranslations(args, languageName, rep)
		if !ok {
			return language.GenerateResult{}
		}
		member = !hasTypeScript(files)
	}
	if len(sources) == 0 {
		if member {
			result = common.AddNpmPackage(result, packageKind, packageName, nil)
		}
		return mergeStale(args, result)
	}

	plans := common.ReadJSSources(args, naming, sources, rep)
	// Why: git ignores the base that `dx sync` writes, so no target can provide it to a file that imports it, also through other files.
	plans = slices.DeleteFunc(plans, func(p common.JSSource) bool {
		extends, readErr := known.extended(args.Config, path.Join(args.Rel, p.Src), p.Refs)
		if readErr != nil {
			rep.Fail(common.InPackage(args.Rel), "javascript: %s: %s: %v", args.Rel, p.Src, readErr)
		}
		return extends
	})
	if rep.Failed() {
		return language.GenerateResult{}
	}

	owners := common.FileOwners(args, javascriptKinds)
	plans = slices.DeleteFunc(plans, func(p common.JSSource) bool { return owners.Hidden(p.Src, naming.Kind(p), p.Name) })
	naming.FindHolders(args, owners, plans)
	claimants := make([]Claimant, 0, len(plans)*2)
	for i := range plans {
		p := &plans[i]
		binary := common.BinaryName(p.Name)
		p.Entry = p.Entry && !common.CoveredBinary(left, javascriptKinds, binaryKind, binary, p.Src)
		if !p.Held {
			claimants = append(claimants, Claimant{Name: p.Name, Source: p.Src, Kind: naming.Kind(*p)})
		}
		if p.Entry {
			holder, covered := common.JSBinaryHolder(left, binaryKind, binary, p.Src, manages(args.File, *p))
			if p.Entry = !covered; covered {
				continue
			}
			claimants = append(claimants, Claimant{Name: binary, Source: path.Join(args.Rel, p.Src), Kind: binaryKind, Holder: holder, Yield: func() { p.Entry = false }})
		}
	}
	if checkErr := common.CheckClaims(left.File, args.OtherGen, common.YieldClaims(left, languageName, claimants)); checkErr != nil {
		rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, checkErr)
		return language.GenerateResult{}
	}

	jest := common.NewJestTests(args, testKind)
	var libraries []string
	for _, p := range plans {
		if p.Test {
			if p.Held || jest.HasCustomRunner(p) {
				continue
			}
			r, generated := jest.Rule(p, languageName, rep)
			if !generated {
				return language.GenerateResult{}
			}
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(p.Refs))
			continue
		}
		libraries = append(libraries, p.Libraries...)
		if !p.Held {
			r := rule.NewRule(libraryKind, p.Name)
			r.SetAttr("srcs", []string{p.Src})
			result.Gen = append(result.Gen, r)
			result.Imports = append(result.Imports, common.WrapRefImportSet(p.Refs))
		}
		if p.Entry {
			if p.Tie != nil {
				rep.Fail(common.InPackage(args.Rel), "javascript: %s: %v", args.Rel, p.Tie)
				return language.GenerateResult{}
			}
			bin := rule.NewRule(binaryKind, common.BinaryName(p.Name))
			bin.SetAttr("main", p.Src)
			bin.SetAttr("data", []string{":" + p.Library})
			result.Gen = append(result.Gen, bin)
			result.Imports = append(result.Imports, common.WrapRefImportSet(nil))
		}
	}
	if member {
		result = common.AddNpmPackage(result, packageKind, packageName, libraries)
	}
	common.MarkFixtureTestonly(args, slices.DeleteFunc(slices.Clone(result.Gen), func(r *rule.Rule) bool {
		return r.Kind() == linkKind
	})...)
	return mergeStale(args, result)
}

func hasTypeScript(files []string) bool {
	for _, f := range files {
		if strings.HasSuffix(f, ".d.ts") || strings.HasSuffix(f, ".d.mts") || strings.HasSuffix(f, ".d.cts") {
			continue
		}
		if common.HasExt(f, []string{".ts", ".tsx", ".mts", ".cts"}) {
			return true
		}
	}
	return false
}

func manages(file *rule.File, p common.JSSource) func(*rule.Rule) bool {
	return func(r *rule.Rule) bool {
		data := r.AttrStrings("data")
		return common.RunsMain(file, r, p.Src) && (IsEntryFile(p.Src) || len(data) == 1 && common.IsLibraryLabel(file, libraryKind, p, data[0]))
	}
}

func mergeStale(args language.GenerateArgs, result language.GenerateResult) language.GenerateResult {
	result = common.DropPackageWithoutManifest(args, javascriptKinds, result, packageKind, packageName)
	return common.MergeStaleOwned(args, result, javascriptKinds, staleRules(args))
}

func staleRules(args language.GenerateArgs) func(*rule.Rule) bool {
	entries, lost := common.NewEntries(args, javascriptKinds), common.LostProgram(args, javascriptKinds)
	return func(r *rule.Rule) bool {
		switch r.Kind() {
		case linkKind:
			return r.Name() == linkName && entries.Gone(npmManifestFile) && entries.Unedited(r)
		case packageKind:
			return false
		case libraryKind:
			return naming.Generates(args, r)
		case testKind:
			return r.AttrString("runner") == "" && naming.Generates(args, r)
		case binaryKind:
			return lost(r)
		}
		return true
	}
}

func init() { common.RegisterLanguage(NewLanguage) }
