package cc

import (
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedSrcExts = []string{".c", ".cc", ".cpp", ".cxx"}

var AssemblyExts = []string{".S"}

var SupportedHdrExts = []string{".h", ".hh", ".hpp", ".hxx"}

var SupportedCudaSrcExts = []string{".cu"}

var SupportedCudaHdrExts = []string{".cuh"}

const LibraryKind = "cc_library"

const QtLibraryKind = "qt_cc_library"

const QtTestKind = "qt_cc_test"

const CudaKind = "cuda_library"

const CudaBinaryKind = "cuda_binary"

const TestKind = "cc_test"

const BinaryKind = "cc_binary"

const BenchKind = "cc_bench"

const FuzzKind = "cc_fuzz_test"

const CudaBenchKind = "cuda_bench"

const QtBinaryKind = "qt_cc_binary"

const QtModuleKind = "qt_qml_module"

const QtRustKind = "qt_rust_library"

func IsTestSource(name string) bool { return strings.HasSuffix(sourceStem(name), "_test") }

func IsNamedForTests(name string) bool {
	s := sourceStem(name)
	return strings.HasPrefix(s, "test_") || s == "test" || s == "tests" ||
		slices.ContainsFunc([]string{"_tests", "-test", "-tests", "Test", "Tests"}, func(suffix string) bool { return strings.HasSuffix(s, suffix) })
}

func sourceStem(name string) string {
	base := path.Base(name)
	if before, _, ok := strings.CutLast(base, "."); ok {
		return before
	}
	return base
}

func IsSource(name string) bool {
	return common.HasExt(path.Base(name), SupportedSrcExts) || common.HasExt(path.Base(name), AssemblyExts)
}

func IsHeader(name string) bool { return common.HasExt(path.Base(name), SupportedHdrExts) }

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func HeaderIdentity(name string) string { return path.Clean(name) }

func HeaderBasename(p string) []string { return []string{filepath.Base(p)} }

func IncludeKeys(pkg, name string) []string {
	var keys []string
	for _, k := range []string{path.Join(pkg, name), path.Clean(name)} {
		if k == ".." || strings.HasPrefix(k, "../") || slices.Contains(keys, k) {
			continue
		}
		keys = append(keys, k)
	}
	return keys
}

func IsCudaSource(name string) bool { return common.HasExt(path.Base(name), SupportedCudaSrcExts) }

func IsCudaHeader(name string) bool { return common.HasExt(path.Base(name), SupportedCudaHdrExts) }
