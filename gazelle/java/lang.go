package java

import (
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "java"

const LibraryKind = "java_library"

const TestKind = "java_test"

var SupportedExts = []string{".java"}

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       "java_binary",
		DefsPackage:    "java:defs.bzl",
		UnresolvedHint: "add a local library, a Maven lock artifact, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestSuffixes:   []string{"Test"},
		OwnsByName:     true,
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		ParsePackage:   ParsePackage,
		IsStdLib:       IsStdLib,
		Candidates:     common.JVMCandidates,
		Variant:        common.AndroidVariant("android_java_library"),
		External:       "maven",
		Tests: &common.TestSpec{
			Kind:       TestKind,
			Name:       TestTargetName,
			IsImplicit: IsTestImplicit,
		},
		TestClass: true,
	})
}

func TestTargetName(src string) (string, error) { return common.SnakeName(src, SupportedExts) }

func IsTestImplicit(imp string) bool {
	if strings.HasPrefix(imp, "org.junit.jupiter.") || strings.HasPrefix(imp, "org.junit.platform.") {
		return false
	}
	return imp == "org.junit" || strings.HasPrefix(imp, "org.junit.")
}

func init() { common.RegisterLanguage(NewLanguage) }
