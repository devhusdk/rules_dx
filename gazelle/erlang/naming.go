package erlang

import (
	"path"
	"regexp"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	AppKind      = "erlang_app"
	NifKind      = "erlang_nif"
	TestKind     = "erlang_test"
	EscriptKind  = "erlang_escript_archive"
	BinaryKind   = "erlang_binary"
	RebarConfig  = common.RebarConfig
	SrcDir       = "src"
	IncludeDir   = "include"
	NifDir       = "c_src"
	TestDir      = "test"
	appSuffix    = "_app"
	testSuffix   = "_test"
	languageName = "erlang"
)

var atomPattern = regexp.MustCompile(`^[a-z][A-Za-z0-9_@]*$`)

func ModuleName(src string) string {
	return strings.TrimSuffix(path.Base(src), ".erl")
}

func IsErlSource(src string) bool { return strings.HasSuffix(src, ".erl") }

func IsAppSource(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, SrcDir+"/") && (strings.HasSuffix(src, ".erl") || strings.HasSuffix(src, ".hrl"))
}

func IsAppHeader(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, IncludeDir+"/") && strings.HasSuffix(src, ".hrl")
}

func IsEunitSource(src string) bool {
	return common.IsLocalPath(src) && path.Dir(src) == TestDir && strings.HasSuffix(src, "_tests.erl")
}

func IsTestHeader(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, TestDir+"/") && strings.HasSuffix(src, ".hrl")
}

func IsNifSource(src string) bool {
	if !common.IsLocalPath(src) || !strings.HasPrefix(src, NifDir+"/") {
		return false
	}
	switch path.Ext(src) {
	case ".c", ".cc", ".cpp":
		return true
	}
	return false
}

func isPlaced(src string) bool {
	return common.HasExt(src, []string{".erl", ".hrl", ".xrl", ".yrl"}) || IsNifSource(src) || IsNifHeader(src)
}

func IsNifHeader(src string) bool {
	if !common.IsLocalPath(src) || !strings.HasPrefix(src, NifDir+"/") {
		return false
	}
	switch path.Ext(src) {
	case ".h", ".hpp":
		return true
	}
	return false
}
