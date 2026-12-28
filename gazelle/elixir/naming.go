package elixir

import (
	"path"
	"slices"
	"strings"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

const (
	AppKind         = "elixir_app"
	TestKind        = "elixir_test"
	EscriptKind     = "elixir_escript_archive"
	BinaryKind      = "elixir_binary"
	LibDir          = "lib"
	configEntry     = "config/config.exs"
	runtimeConfig   = "config/runtime.exs"
	phoenixEndpoint = "Phoenix.Endpoint"
	SrcDir          = "src"
	IncludeDir      = "include"
	TestDir         = "test"
	TestHelper      = "test_helper.exs"
	testSuffix      = "_test"
	supportSuffix   = "_test_support"
	cliSuffix       = "_cli"
	languageName    = "elixir"
	erlExt          = ".erl"
	hrlExt          = ".hrl"
)

var MixFile = common.ManifestName("hex")

func IsLibSource(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, LibDir+"/") && strings.HasSuffix(src, ".ex")
}

func isErlangSource(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, SrcDir+"/") && path.Ext(src) == erlExt || isErlangHeader(src)
}

func isErlangHeader(src string) bool {
	return common.IsLocalPath(src) && path.Ext(src) == hrlExt && (strings.HasPrefix(src, SrcDir+"/") || strings.HasPrefix(src, IncludeDir+"/"))
}

func isAppSource(src string) bool {
	return IsLibSource(src) || isErlangSource(src)
}

func erlangModuleOf(file string) string {
	return strings.TrimSuffix(path.Base(file), erlExt)
}

func IsTestSource(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, TestDir+"/") && strings.HasSuffix(src, "_test.exs")
}

func isTestHelper(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, TestDir+"/") && path.Base(src) == TestHelper
}

func isSupportSource(src string) bool {
	return common.IsLocalPath(src) && strings.HasPrefix(src, TestDir+"/") && strings.HasSuffix(src, ".ex")
}

type Mix struct {
	App       string
	Version   string
	Mod       string
	Escript   string
	Umbrella  bool
	Env       string
	ExtraApps []string

	NoWarnUndefined []string

	Deps, TestDeps []string

	SupportDirs []string
}

func ParseMix(content []byte) Mix {
	toks := lex(string(content))
	attrs := make(map[string]string)
	for i := 0; i+2 < len(toks); i++ {
		if toks[i].is(tkPunct, "@") && toks[i+1].kind == tkIdent && toks[i+2].kind == tkString && !toks[i+2].interp {
			if _, seen := attrs[toks[i+1].val]; !seen {
				attrs[toks[i+1].val] = toks[i+2].val
			}
		}
	}
	var m Mix
	var main string
	escript := false
	for i, t := range toks {
		if t.kind != tkKey {
			continue
		}
		next := func(k int) token {
			if i+k < len(toks) {
				return toks[i+k]
			}
			return token{}
		}
		switch t.val {
		case "app":
			if m.App == "" && next(1).kind == tkAtom {
				m.App = next(1).val
			}
		case "version":
			if m.Version != "" {
				continue
			}
			switch {
			case next(1).kind == tkString && !next(1).interp:
				m.Version = next(1).val
			case next(1).is(tkPunct, "@") && next(2).kind == tkIdent:
				m.Version = attrs[next(2).val]
			}
		case "mod":
			if m.Mod == "" && next(1).is(tkPunct, "{") && next(2).kind == tkAlias && !strings.HasPrefix(next(2).val, moduleKeyword) {
				m.Mod = strings.TrimPrefix(next(2).val, "Elixir.")
			}
		case "escript":
			escript = true
		case "main_module":
			if main == "" && next(1).kind == tkAlias && !strings.HasPrefix(next(1).val, moduleKeyword) {
				main = strings.TrimPrefix(next(1).val, "Elixir.")
			}
		case "apps_path":
			m.Umbrella = true
		}
	}
	m.SupportDirs = supportDirs(toks)
	if escript {
		m.Escript = main
	}
	m.Env, m.ExtraApps = applicationKeys(toks)
	m.NoWarnUndefined = noWarnUndefined(toks)
	m.Deps, m.TestDeps = startedDeps(toks)
	return m
}

func supportDirs(toks []token) []string {
	if !slices.ContainsFunc(toks, func(t token) bool { return t.kind == tkKey && t.val == "elixirc_paths" }) {
		return nil
	}
	var dirs []string
	for _, t := range toks {
		if t.kind == tkString && !t.interp && strings.HasPrefix(t.val, TestDir+"/") {
			dirs = append(dirs, path.Clean(t.val))
		}
	}
	return dirs
}

func Owns(r *rule.Rule) bool {
	srcs := r.AttrStrings("srcs")
	if len(srcs) == 0 {
		return false
	}
	switch r.Kind() {
	case AppKind:
		if r.Name() == "" {
			return false
		}
		for _, src := range srcs {
			if !isAppSource(src) && !isSupportSource(src) {
				return false
			}
		}
		return true
	case TestKind:
		for _, src := range srcs {
			if !IsTestSource(src) && !isTestHelper(src) {
				return false
			}
		}
		return true
	}
	return false
}
