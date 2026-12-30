package kotlin

import (
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const languageName = "kotlin"

const BinaryKind = "kotlin_binary"

const LibraryKind = "kotlin_library"

const TestKind = "kotlin_test"

const benchKind = "kotlin_bench"

var SupportedExts = []string{".kt"}

var testNames = common.TestNames{Prefix: "Test", Suffixes: []string{"Test", "Tests", "TestCase"}, FrameworkSuffixes: map[string]string{"Spec": common.Kotest}}

var sourceRoots = common.NewJVMSourceRoots(languageName, SupportedExts, testNames, Parse, fileClass).WithSourceSets(projectSets)

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		Projects:       sourceRoots,
		MavenLayout:    true,
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binary:         true,
		FileClass:      fileClass,
		DefsPackage:    "kotlin:defs.bzl",
		UnresolvedHint: "add a local library, a Maven artifact with dx add maven:<group>:<artifact> <version>, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestNames:      testNames,
		SourceSets:     common.KotlinSourceSets(),
		CommonSource:   isCommon,
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		ParsesAhead:    true,
		IsStdLib:       IsStdLib,
		Companions:     common.KotlinTestAnnotationOwners,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"java"},
		Android:        true,
		External:       "maven",
		Resources:      true,
		Processors:     true,
		SourcePlugins:  common.ComposePlugins,
		CompileDeps:    []string{"associates"},
		Associates:     true,
		Tests: &common.TestSpec{
			Kind: TestKind,
			Name: TestTargetName,
		},
		TestClass: true,
		BenchKind: benchKind,
		OptIns:    optIns,
	})
}

func TestTargetName(src string) (string, error) {
	return common.SnakeName(strings.ReplaceAll(src, "/", "_"), SupportedExts)
}

func init() {
	common.RegisterWrittenAttr(common.OptInAttr, []string{LibraryKind, BinaryKind, TestKind, benchKind}, declaredByScript)
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
