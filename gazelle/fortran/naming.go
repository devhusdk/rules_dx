package fortran

import "github.com/devhusdk/rules_dx/gazelle/common"

const (
	LibraryKind = "fortran_library"
	BinaryKind  = "fortran_binary"
	TestKind    = "fortran_test"
)

var fixedFormExts = []string{".f", ".F"}

var freeFormExts = []string{".f90", ".f95", ".f03", ".f08", ".F90", ".F95", ".F03", ".F08"}

var SupportedExts = append(append([]string{}, fixedFormExts...), freeFormExts...)

func isSupported(name string) bool { return common.HasExt(name, SupportedExts) }

func isFixedForm(name string) bool { return common.HasExt(name, fixedFormExts) }

func IsTestSource(name string) bool {
	return isSupported(name) && common.IsTestSource(name, SupportedExts, []string{"_test"})
}
