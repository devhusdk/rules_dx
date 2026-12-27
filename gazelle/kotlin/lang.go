package kotlin

import (
	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "kotlin"

const BinaryKind = "kotlin_binary"

const LibraryKind = "kotlin_library"

const TestKind = "kotlin_test"

var SupportedExts = []string{".kt"}

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binary:         true,
		FileClass:      fileClass,
		DefsPackage:    "kotlin:defs.bzl",
		UnresolvedHint: "add a local library, a Maven lock artifact, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestSuffixes:   []string{"Test", "Tests", "TestCase"},
		SourceSets:     common.MavenSourceSets(nil),
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		IsStdLib:       IsStdLib,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"java"},
		Android:        true,
		External:       "maven",
		CompileDeps:    []string{"associates"},
		Tests: &common.TestSpec{
			Kind: TestKind,
			Name: TestTargetName,
		},
		TestClass: true,
	})
}

func TestTargetName(src string) (string, error) { return common.SnakeName(src, SupportedExts) }

func init() { common.RegisterLanguage(NewLanguage) }
