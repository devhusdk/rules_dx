package erlang

import (
	"path"
	"regexp"
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	AppKind        = "erlang_app"
	NifKind        = "erlang_nif"
	TestAppKind    = "erlang_test_app"
	OptsKind       = "erlang_erlc_opts"
	BytecodeKind   = "erlang_bytecode"
	EunitKind      = "erlang_eunit_test"
	AppTarget      = "erlang_app"
	RebarConfig    = common.RebarConfig
	SrcDir         = "src"
	IncludeDir     = "include"
	NifDir         = "c_src"
	TestDir        = "test"
	TestAppTarget  = "test_erlang_app"
	TestOptsTarget = "test_erlc_opts"
	TestModules    = "test_modules"
	languageName   = "erlang"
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
