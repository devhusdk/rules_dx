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
	return common.HasExt(name, TestSourceExts) && common.IsTestSource(name, TestSourceExts, TestSourceSuffixes)
}

func namedLikeTest(src string) bool {
	return strings.HasPrefix(path.Base(src), "test") && common.HasExt(src, TestSourceExts) && !IsTestFile(src)
}

func misnamedTest(src string, module Module) bool {
	if !namedLikeTest(src) {
		return false
	}
	if strings.HasPrefix(path.Base(src), "test_") {
		return module.DefinesTests || module.RunsMain
	}
	return module.TestCases
}

func testNameFor(file string) string {
	stem := strings.TrimPrefix(strings.TrimPrefix(ModuleName(path.Base(file)), "test"), "_")
	if stem == "" || stem == "s" {
		stem = path.Base(path.Dir(file))
	}
	if stem == "." {
		stem = "main"
	}
	return path.Join(path.Dir(file), stem+"_test.py")
}

func IsConftest(name string) bool { return path.Base(name) == "conftest.py" }

func ModuleName(name string) string { return common.Stem(name, SupportedExts) }

func TargetName(name string) (string, error) { return common.Normalize(ModuleName(name)) }

func sourceTargetName(src string) (string, error) {
	return TargetName(strings.ReplaceAll(src, "/", "-"))
}

type Claimant = common.Claimant
