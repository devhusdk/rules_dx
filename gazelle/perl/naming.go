package perl

import (
	"path"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".pm"}

var programExts = []string{scriptExt, psgiExt, buildExt}

const (
	LibraryKind = "perl_library"
	TestKind    = "perl_test"
	BinaryKind  = "perl_binary"
	benchKind   = "perl_bench"
	libDir      = "lib"
	testDir     = "t"
	testExt     = ".t"
	scriptExt   = ".pl"
	psgiExt     = ".psgi"
	buildExt    = ".PL"
)

func ModuleName(pkg, src string) string {
	full := strings.Split(path.Join(pkg, src), "/")
	start := -1
	for i := len(full) - 2; i >= 0; i-- {
		if full[i] == libDir {
			start = i + 1
			break
		}
	}
	rel := path.Clean(src)
	if start >= 0 {
		rel = strings.Join(full[start:], "/")
	}
	rel = strings.TrimSuffix(rel, path.Ext(rel))
	return strings.ReplaceAll(rel, "/", "::")
}

func TestTargetName(src string) (string, error) {
	name := strings.TrimSuffix(strings.TrimPrefix(src, testDir+"/"), testExt)
	return common.Normalize(strings.ReplaceAll(name, "/", "_") + "_test")
}
