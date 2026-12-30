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

var sbtFrameworks = []common.SbtFramework{
	{Import: "munit", Package: "munit"},
	{Import: "utest", Package: "utest.runner"},
	{Import: "org.specs2", Package: "org.specs2.runner"},
	{Import: "zio.test", Package: "zio.test.sbt"},
	{Import: "weaver", Package: "weaver.framework"},
	{Import: "hedgehog", Package: "hedgehog.sbt"},
	{Import: "minitest", Package: "minitest.runner"},
	{Import: "verify", Package: "verify.runner"},
	{Import: "org.junit", Package: "com.novocode.junit"},
	{Import: "org.junit.jupiter", Package: "com.github.sbt.junit.jupiter.api"},
	{Import: "org.scalacheck", Package: "org.scalacheck"},
}

var testNames = common.TestNames{Prefix: "Test", Suffixes: []string{"Test", "Tests", "TestCase", "Spec", "Suite"}}

var sourceRoots = common.NewJVMSourceRoots(languageName, SupportedExts, testNames, Parse, nil).WithSourceSets(projectSets)

func NewLanguage() language.Language {
	return common.NewClassLang(common.ClassLangSpec{
		Projects:       sourceRoots,
		MavenLayout:    true,
		LanguageName:   languageName,
		LibraryKind:    LibraryKind,
		MainRule:       BinaryKind,
		Binary:         true,
		DefsPackage:    "scala:defs.bzl",
		UnresolvedHint: "add a local library, a Maven artifact with dx add maven:<group>:<artifact> <version>, or a # gazelle:resolve mapping on the qualified import or its package",
		Exts:           SupportedExts,
		TestNames:      testNames,
		ClassIDs:       true,
		PackageIDs:     true,
		Parse:          Parse,
		ParsesAhead:    true,
		IsStdLib:       IsStdLib,
		Provided:       provided,
		Candidates:     common.JVMCandidates,
		Peers:          []string{"java", "twirl"},
		DefaultImport:  DefaultImport,
		SourceSets:     common.MavenSourceSets(sourceSets),
		External:       "maven",
		LowerObjects:   true,
		Resources:      true,
		Tests:          &common.TestSpec{Kind: TestKind, Name: TestTargetName, IsImplicit: isTestImplicit},
		BenchKind:      "scala_bench",
		SbtFrameworks:  sbtFrameworks,
	})
}

func isTestImplicit(imp string) bool {
	return imp == "org.scalatest" || strings.HasPrefix(imp, "org.scalatest.")
}

func init() {
	common.RegisterLanguage(NewLanguage)
	common.RegisterProjectFolders(sourceRoots)
}
