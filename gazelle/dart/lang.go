package dart

import (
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
	languageName       = "dart"
	LibraryKind        = "dart_library"
	BinaryKind         = "dart_binary"
	TestKind           = "dart_test"
	FlutterLibraryKind = "flutter_library"
	FlutterTestKind    = "flutter_test"
	MetadataKind       = "dart_package_metadata"
	MetadataName       = "pubspec-metadata"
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
		MatchAttrs:     []string{"package"},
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

	FlutterLibraryKind: libraryKind(),
	FlutterTestKind:    entryKind(),

	MetadataKind: metadataKind(),
}

type dartLang struct {
	*common.SingleLang
}

func NewLanguage() language.Language {
	return &dartLang{SingleLang: common.NewSingleLang(common.SingleLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		Kinds:          dartKinds,
		ExtraKinds:     []string{BinaryKind, TestKind, FlutterLibraryKind, FlutterTestKind, MetadataKind},
		KindDefs:       map[string]string{FlutterLibraryKind: "flutter:defs.bzl", FlutterTestKind: "flutter:defs.bzl"},
		DefsPackage:    "dart:defs.bzl",
		ImportAttr:     "srcs",
		IsImportSource: func(name string) bool { return common.HasExt(name, []string{".dart"}) },
		External:       "pub",
		UnresolvedHint: "declare the package in the pub manifest, run pub get, and name the pub lock in a from_lock tag in MODULE.bazel; or add an exact # gazelle:resolve dart mapping",
		Generate:       generateRules,
	})}
}

func (l *dartLang) Imports(c *config.Config, r *rule.Rule, f *rule.File) []resolve.ImportSpec {
	if r.Kind() != LibraryKind && r.Kind() != FlutterLibraryKind {
		return nil
	}
	defer common.UnmapKinds(c, f, dartKinds)()
	return []resolve.ImportSpec{{Lang: languageName, Imp: packageName(r, f)}}
}

func (l *dartLang) Resolve(c *config.Config, ix *resolve.RuleIndex, _ *repo.RemoteCache, r *rule.Rule, raw any, from label.Label) {
	spec := l.ResolveSpecFor(c, r, from)
	spec.WellKnown = make(map[string]string)
	names, _ := common.UnwrapImportSet(raw)
	for _, name := range names {
		if strings.HasPrefix(name, ":") {
			spec.WellKnown[name] = name
		}
	}
	common.ResolveSingle(c, ix, r, raw, from, spec)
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
