package julia

import (
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	LibraryKind  = "julia_library"
	TestKind     = "julia_test"
	BinaryKind   = "julia_binary"
	benchKind    = "julia_bench"
	SrcDir       = "src"
	ExtDir       = "ext"
	TestDir      = "test"
	TestEntry    = "test/runtests.jl"
	languageName = "julia"
)

var ProjectFile = common.ManifestName("julia")

func IsSrc(src string) bool {
	return common.IsLocalPath(src) && (strings.HasPrefix(src, SrcDir+"/") || strings.HasPrefix(src, ExtDir+"/")) && strings.HasSuffix(src, ".jl")
}

func IsTestSrc(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, TestDir+"/") && strings.HasSuffix(src, ".jl")
}

func Owns(r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if len(srcs) == 0 || r.Name() == "" {
		return false
	}
	var ok func(string) bool
	switch r.Kind() {
	case LibraryKind:
		ok = IsSrc
	case TestKind:
		ok = IsTestSrc
	default:
		return false
	}
	for _, src := range srcs {
		if !ok(src) {
			return false
		}
	}
	return true
}

func couldWrite(r *rule.Rule, files []string) bool {
	if !Owns(r) {
		return false
	}
	if r.Kind() == LibraryKind {
		return slices.Contains(files, SrcDir+"/"+r.Name()+".jl")
	}
	return strings.HasSuffix(r.Name(), "_test") && slices.Contains(files, TestEntry) && common.AllMatch(files, IsTestSrc)
}
