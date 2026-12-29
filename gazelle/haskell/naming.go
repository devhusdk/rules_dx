package haskell

import (
	"path/filepath"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".hs", ".hsc", ".lhs"}

var TestSourceSuffixes = []string{"Spec", "Test", "Tests"}

const LibraryKind = "haskell_library"

const BinaryKind = "haskell_binary"

const TestKind = "haskell_test"

const CabalPathsKind = "haskell_cabal_paths"

func IsTestSource(name string) bool {
	return common.IsTestSource(name, SupportedExts, TestSourceSuffixes)
}

func TestTargetName(src string) (string, error) {
	name, err := common.Normalize(Identity(src))
	if err != nil || IsTestSource(src) {
		return name, err
	}
	return common.UnitTestName(name), nil
}

const bootSuffix = "-boot"

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func Identity(name string) string { return common.Stem(name, SupportedExts) }

func declaredModule(path string) ([]string, error) {
	content, err := common.ReadOptional(path)
	if err != nil {
		return nil, err
	}
	if m := ParseModule(content); m != "" {
		return []string{m}, nil
	}
	return []string{Identity(filepath.Base(path))}, nil
}
