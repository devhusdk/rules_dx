package scala

import (
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "scala"

const BinaryKind = "scala_binary"

const LibraryKind = "scala_library"

var SupportedExts = []string{".scala"}

const TestKind = "scala_test"

func TestTargetName(src string) (string, error) {
	return common.SnakeName(strings.ReplaceAll(src, "/", "_"), SupportedExts)
}

var testNames = common.TestNames{Prefix: "Test", Suffixes: []string{"Test", "Spec", "Suite"}}

var sourceRoots = common.NewJVMSourceRoots(SupportedExts, testNames, Parse)

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		Projects:       sourceRoots,
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binary:         true,
		DefsPackage:    "scala:defs.bzl",
		UnresolvedHint: "add a local library, a Maven lock artifact, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestNames:      testNames,
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		IsStdLib:       IsStdLib,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"java"},
		DefaultImport:  defaultImport,
		SourceSets:     common.MavenSourceSets(sourceSets),
		External:       "maven",
		Tests:          &common.TestSpec{Kind: TestKind, Name: TestTargetName, IsImplicit: isTestImplicit},
	})
}

func isTestImplicit(imp string) bool {
	return imp == "org.scalatest" || strings.HasPrefix(imp, "org.scalatest.")
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
