package fortran

import (
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	LibraryKind = "fortran_library"
	BinaryKind  = "fortran_binary"
	TestKind    = "fortran_test"
)

var fixedFormExts = []string{".f", ".for", ".F", ".FOR", ".fpp", ".FPP"}

var freeFormExts = []string{".f90", ".f95", ".f03", ".f08", ".F90", ".F95", ".F03", ".F08"}

var SupportedExts = append(append([]string{}, fixedFormExts...), freeFormExts...)

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func isFixedForm(name string) bool { return common.HasExt(name, fixedFormExts) }

func IsTestSource(name string) bool {
	return isSupported(name) && common.IsTestSource(name, SupportedExts, []string{"_test"})
}

func inTestDir(rel string) bool {
	return slices.Contains(strings.Split(rel, "/"), "test")
}

func testName(src string) (string, error) {
	name, err := common.SnakeName(src, SupportedExts)
	if err != nil || strings.HasSuffix(name, "_test") {
		return name, err
	}
	return common.UnitTestName(name), nil
}
