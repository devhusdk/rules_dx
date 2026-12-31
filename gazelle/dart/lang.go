package dart

import (
	"cmp"
	"maps"
	"path"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

const (
	languageName       = "dart"
	LibraryKind        = "dart_library"
	BinaryKind         = "dart_binary"
	TestKind           = "dart_test"
	FlutterLibraryKind = "flutter_library"
	FlutterTestKind    = "flutter_test"
	MetadataKind       = "dart_package_metadata"
	MetadataName       = "pubspec-metadata"
	flutterDefs        = "flutter:defs.bzl"
)

func entryKind() rule.KindInfo {
	merge := map[string]bool{"deps": true, "main": true, "srcs": true}
	return rule.KindInfo{
		MatchAttrs:     []string{"main"},
		NonEmptyAttrs:  map[string]bool{"main": true},
		MergeableAttrs: merge,
		ResolveAttrs:   map[string]bool{"deps": true},
	}
}

func libraryKind() rule.KindInfo {
	return rule.KindInfo{
		NonEmptyAttrs:  map[string]bool{"srcs": true},
		MergeableAttrs: map[string]bool{"deps": true, "package": true, "srcs": true},
		ResolveAttrs:   map[string]bool{"deps": true},
	}
}

func metadataKind() rule.KindInfo {
	return rule.KindInfo{
		MatchAttrs:     []string{"package_name"},
		NonEmptyAttrs:  map[string]bool{"package_name": true},
		MergeableAttrs: map[string]bool{"package_name": true},
	}
}

var dartKinds = map[string]rule.KindInfo{
	LibraryKind: libraryKind(),
	BinaryKind:  entryKind(),
	TestKind:    entryKind(),

	FlutterLibraryKind: flutterLibraryKind(),
	FlutterTestKind:    entryKind(),

	MetadataKind: metadataKind(),
}

func allKinds() map[string]rule.KindInfo {
	kinds := maps.Clone(dartKinds)
	maps.Copy(kinds, flutterAppKinds)
	kinds[configKind] = configKindInfo()
	return kinds
}

func kindDefs() map[string]string {
	defs := map[string]string{FlutterLibraryKind: flutterDefs, FlutterTestKind: flutterDefs}
	for kind := range flutterAppKinds {
		defs[kind] = flutterDefs
	}
	return defs
}

type dartLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &dartLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          allKinds(),
		ExtraKinds:     append([]string{BinaryKind, TestKind, FlutterLibraryKind, FlutterTestKind, MetadataKind, configKind}, slices.Sorted(maps.Keys(flutterAppKinds))...),
		KindDefs:       kindDefs(),
		IndexKinds:     []string{FlutterLibraryKind},
		DefsPackage:    "dart:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(name string) bool { return common.HasExt(name, []string{".dart"}) },
		External:       "pub",
		AnyHubKinds:    []string{configKind},
		UnresolvedHint: "declare the package in the pub manifest, run pub get, and name the pub lock in a from_lock tag in MODULE.bazel; or add an exact # gazelle:resolve dart mapping",
		Find:           findImport,
		Generate: func(args language.GenerateArgs, _ map[string]rule.KindInfo, rep common.Reporter) language.GenerateResult {
			return addRootConfig(args, generateRules(args, dartKinds, rep), rep)
		},
	})}
}

func (l *dartLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if !isLibrary(r.Kind()) {
		return nil
	}
	defer common.UnmapKinds(c, f, dartKinds)()
	if r.Kind() == FlutterLibraryKind && f != nil && r.Attr("srcs") == nil && shipsFiles(r) {
		common.KeepUnnamed(c, label.New("", f.Pkg, r.Name()))
	}
	name := packageName(r, f)
	whole := resolve.ImportSpec{Lang: languageName, Imp: name}
	files := fileSpecs(name, r, f)
	if len(files) == 0 || len(files) < len(r.AttrStrings("srcs")) {
		return l.Indexed(r, f, append(files, whole))
	}
	files = l.Indexed(r, f, files)
	if r.Name() != name && slices.ContainsFunc(f.Rules, func(other *rule.Rule) bool {
		return other.Name() == name && isLibrary(other.Kind()) && packageName(other, f) == name
	}) {
		return files
	}
	return append(files, whole)
}

func fileSpecs(packageName string, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if f == nil {
		return nil
	}
	var specs []resolve.ImportSpec
	for _, src := range common.LocalSources(f, r, "srcs") {
		if !strings.HasSuffix(src, sourceExt) {
			continue
		}
		specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: path.Join(f.Pkg, src)})
		if public, ok := strings.CutPrefix(src, libDir+"/"); ok {
			specs = append(specs, resolve.ImportSpec{Lang: languageName, Imp: packageScheme + packageName + "/" + public})
		}
	}
	return specs
}

func wrapRefs(refs []common.ImportRef) any {
	slices.SortFunc(refs, func(a, b common.ImportRef) int { return cmp.Compare(a.Spec, b.Spec) })
	return common.WrapRefImportSet(slices.Compact(refs))
}

func findImport(c *config.Config, ix *resolve.RuleIndex, ref common.ImportRef) common.JSLookup {
	if ref.Spec == materialIcons {
		return common.JSLookup{Override: common.RulesDxLabel(c, "flutter", materialIcons), HasOverride: true}
	}
	whole := resolve.ImportSpec{Lang: languageName, Imp: ref.Root}
	if override, mapped := common.FindRuleWithOverride(c, whole, languageName); mapped {
		return common.JSLookup{Override: override, HasOverride: true}
	}
	file := resolve.ImportSpec{Lang: languageName, Imp: ref.Spec}
	if matches := ix.FindRulesByImportWithConfig(c, file, languageName); len(matches) > 0 {
		return common.JSLookup{Matches: matches}
	}
	return common.JSLookup{Matches: ix.FindRulesByImportWithConfig(c, whole, languageName)}
}

func packageName(r *rule.Rule, f *rule.File) string {
	if ref := r.AttrString("package"); ref != "" && f != nil {
		metadata, _ := common.LocalSource(f.Pkg, ref)
		if m := common.ExistingRule(f, MetadataKind, metadata); m != nil && m.AttrString("package_name") != "" {
			return m.AttrString("package_name")
		}
	}
	return r.Name()
}

func init() { common.RegisterLanguage(NewLanguage) }
