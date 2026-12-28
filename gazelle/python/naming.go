package python

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".py", ".pyi"}

var TestSourceExts = []string{".py"}

var TestSourceSuffixes = []string{"_test"}

func IsTestFile(name string) bool {
	base := path.Base(name)
	if !common.HasExt(base, TestSourceExts) {
		return false
	}
	if strings.HasPrefix(base, "test_") && base != "test_.py" {
		return true
	}
	return common.IsTestSource(name, TestSourceExts, TestSourceSuffixes)
}

func unittestName(name string) bool {
	return strings.HasPrefix(path.Base(name), "test") && common.HasExt(name, TestSourceExts) && !IsTestFile(name)
}

func testTargetName(src string) (string, error) {
	name, err := sourceTargetName(src)
	if err != nil || IsTestFile(src) {
		return name, err
	}
	return common.UnitTestName(name), nil
}

func IsConftest(name string) bool { return path.Base(name) == "conftest.py" }

func ModuleName(name string) string { return common.Stem(name, SupportedExts) }

func TargetName(name string) (string, error) { return common.Normalize(ModuleName(name)) }

func sourceTargetName(src string) (string, error) {
	return TargetName(strings.ReplaceAll(src, "/", "-"))
}

type Claimant = common.Claimant
