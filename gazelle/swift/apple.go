package swift

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	IOSAppKind     = "apple_ios_app"
	MacOSAppKind   = "apple_macos_app"
	iosAppTestKind = "apple_ios_app_test"
	appleDefs      = "apple:defs.bzl"
	iosPlatform    = "ios_sim_arm64"
	appSuffix      = "_app"
	appVersion     = "1.0"
)

var appKindInfo = rule.KindInfo{
	NonEmptyAttrs:  map[string]bool{"entry": true, "library": true, "srcs": true},
	MergeableAttrs: map[string]bool{"entry": true},
}

var appKinds = map[string]rule.KindInfo{IOSAppKind: appKindInfo, MacOSAppKind: appKindInfo}

func AppKind(src common.ParsedSource) string {
	if !src.Main {
		return ""
	}
	ios := slices.Contains(src.Imports, "UIKit")
	macos := slices.Contains(src.Imports, "AppKit")
	switch {
	case ios && !macos:
		return IOSAppKind
	case macos && !ios:
		return MacOSAppKind
	}
	return ""
}

func appEntries(args language.GenerateArgs, parsed parseCache, rep common.Reporter) (map[string]bool, string) {
	entries := make(map[string]bool)
	kinds := make(map[string]bool)
	for _, file := range args.RegularFiles {
		if !isSupported(file) || IsTestSource(file) || IsEntryFile(file) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		if !ok {
			continue
		}
		if kind := AppKind(parsed.get(content)); kind != "" {
			entries[file] = true
			kinds[kind] = true
		}
	}
	if len(kinds) != 1 {
		return nil, ""
	}
	for kind := range kinds {
		return entries, kind
	}
	return nil, ""
}

func appMainFiles(args language.GenerateArgs, parsed parseCache, rep common.Reporter) map[string]bool {
	mains := make(map[string]bool)
	for _, file := range args.RegularFiles {
		if !IsEntryFile(file) {
			continue
		}
		content, ok := common.ReadReported(rep.Fail, languageName, args.Dir, args.Rel, file)
		imports := parsed.get(content).Imports
		mains[file] = ok && (slices.Contains(imports, "UIKit") || slices.Contains(imports, "AppKit"))
	}
	return mains
}

func BundleID(library string) string {
	return "com.example." + strings.ReplaceAll(library, "_", "-")
}

func appRule(kind, library string) *rule.Rule {
	r := rule.NewRule(kind, library+appSuffix)
	r.SetAttr("entry", ":"+library)
	if kind == IOSAppKind {
		r.SetAttr("platforms", []string{iosPlatform})
	}
	r.SetAttr("bundle_id", BundleID(library))
	r.SetAttr("version", appVersion)
	return r
}
