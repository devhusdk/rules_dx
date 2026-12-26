package erlang

import (
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func importsOf(t *testing.T, kind, build string, files map[string]string) (required, optional string) {
	t.Helper()
	all := map[string]string{"pkg/demo/src/demo.app.src": "{application, demo, []}.\n"}
	maps.Copy(all, files)
	args := fixture.Args(t, "pkg/demo", all, nil)
	args.File = fixture.DirectivesFile(t, build)
	result := NewLanguage().GenerateRules(args)
	i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == kind })
	if i < 0 {
		t.Fatalf("generated %v, want an %s", result.Gen, kind)
	}
	refs, ok := common.UnwrapRefImportSet(result.Imports[i])
	if !ok {
		t.Fatalf("the %s has imports %v, want references", kind, result.Imports[i])
	}
	var must, may []string
	for _, ref := range refs {
		if ref.Optional {
			may = append(may, ref.Root)
		} else {
			must = append(must, ref.Root)
		}
	}
	slices.Sort(must)
	slices.Sort(may)
	return strings.Join(must, " "), strings.Join(may, " ")
}

func TestConditions(t *testing.T) {
	for _, tc := range []struct {
		name, src, want string
	}{
		{"ifdef of a macro nobody defines", "-ifdef(X).\nf() -> a:f().\n-endif.\ng() -> b:f().\n", "b"},
		{"ifndef of a macro nobody defines", "-ifndef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"else", "-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "b"},
		{"define", "-define(X, 1).\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"define with arguments", "-define(X(A), A).\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"define of a quoted name", "-define('x y', 1).\n-ifdef('x y').\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"define after the condition", "-ifdef(X).\nf() -> a:f().\n-endif.\n-define(X, 1).\n", ""},
		{"undef", "-define(X, 1).\n-undef(X).\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "b"},
		{"define in an off branch", "-ifdef(X).\n-define(Y, 1).\n-endif.\n-ifdef(Y).\nf() -> a:f().\n-endif.\n", ""},
		{"undef in an off branch", "-define(Y, 1).\n-ifdef(X).\n-undef(Y).\n-endif.\n-ifdef(Y).\nf() -> a:f().\n-endif.\n", "a"},
		{"if with an expression", "-if(?OTP_RELEASE >= 26).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"elif with an expression", "-ifdef(X).\nf() -> a:f().\n-elif(?OTP_RELEASE >= 26).\nf() -> b:f().\n-else.\nf() -> z:f().\n-endif.\n", "b z"},
		{"elif after a branch that is on", "-define(X, 1).\n-ifdef(X).\nf() -> a:f().\n-elif(?OTP_RELEASE >= 26).\nf() -> b:f().\n-else.\nf() -> z:f().\n-endif.\n", "a"},
		{"define behind an expression", "-if(?OTP_RELEASE >= 26).\n-define(X, 1).\n-endif.\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"undef behind an expression", "-define(X, 1).\n-if(?OTP_RELEASE >= 26).\n-undef(X).\n-endif.\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"on inside off", "-define(Y, 1).\n-ifdef(X).\n-ifdef(Y).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\ng() -> z:f().\n-endif.\nh() -> d:f().\n", "d"},
		{"off inside on", "-ifndef(X).\n-ifdef(Y).\nf() -> a:f().\n-endif.\ng() -> b:f().\n-endif.\n", "b"},
		{"macro of the compiler", "-ifdef(OTP_RELEASE).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"condition in a comment and a string", "%% -ifdef(X).\nf() -> \"\n-ifdef(X).\n\", a:f().\n", "a"},
		{"condition without an end", "-ifdef(X).\nf() -> a:f().\n", "a"},
		{"end without a condition", "-endif.\n-ifdef(X).\nf() -> a:f().\n-endif.\n", "a"},
		{"two else", "-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-else.\nf() -> z:f().\n-endif.\n", "a b z"},
		{"syntax error", "-ifdef(X).\nf() -> a:f().\n-endif.\ng( -> .\n", "a"},
		{"macro of a header of the app", "-include(\"set.hrl\").\n-ifdef(SET).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"macro a header of the app undefines", "-define(GONE, 1).\n-include(\"set.hrl\").\n-ifdef(GONE).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "b"},
		{"macro of a header a header includes", "-include(\"outer.hrl\").\n-ifdef(SET).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a"},
		{"header included in an off branch", "-ifdef(X).\n-include(\"set.hrl\").\n-endif.\n-ifdef(SET).\nf() -> a:f().\n-endif.\n", ""},
		{"header included behind an expression", "-if(?OTP_RELEASE >= 26).\n-include(\"set.hrl\").\n-endif.\n-ifdef(SET).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"headers that include each other", "-include(\"ring.hrl\").\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"header named by a macro", "-include(?HEADER).\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
		{"header that is not in the app", "-include_lib(\"kernel/include/file.hrl\").\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n", "a b"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, _ := importsOf(t, AppKind, "", map[string]string{
				"pkg/demo/src/demo.erl":      "-module(demo).\n" + tc.src,
				"pkg/demo/src/set.hrl":       "-define(SET, 1).\n-undef(GONE).\n",
				"pkg/demo/src/ring.hrl":      "-include(\"ring_back.hrl\").\n",
				"pkg/demo/src/ring_back.hrl": "-include(\"ring.hrl\").\n",
				"pkg/demo/include/outer.hrl": "-include(\"set.hrl\").\n",
			})
			if got != tc.want {
				t.Errorf("the app needs %q, want %q", got, tc.want)
			}
		})
	}
}

func TestMacrosOfTheBuild(t *testing.T) {
	const either = "-module(demo).\n-ifdef(X).\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n"
	for _, tc := range []struct {
		name, build string
		files       map[string]string
		want        string
	}{
		{"none", "", nil, "b"},
		{"erl_opts", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, [debug_info, {d, 'X'}]}.\n"}, "a"},
		{"erl_opts with a value", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, [{d, 'X', y}]}.\n"}, "a"},
		{"erl_opts in a comment", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, [\n%% {d, 'X'}\n]}.\n"}, "b"},
		{"erl_opts of the umbrella", "", map[string]string{"rebar.config": "{erl_opts, [{d, 'X'}]}.\n"}, "a"},
		{"erl_opts of a profile", "", map[string]string{"pkg/demo/rebar.config": "{profiles, [{prod, [{erl_opts, [{d, 'X'}]}]}]}.\n"}, "a b"},
		{"erl_opts of a platform", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, [{platform_define, \"^2\", 'X'}]}.\n"}, "a b"},
		{"erl_opts written twice", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, []}.\n{erl_opts, [{d, 'X'}]}.\n"}, "a b"},
		{"rebar.config that does not parse", "", map[string]string{"pkg/demo/rebar.config": "{erl_opts, [\n"}, "a b"},
		{"rebar.config.script", "", map[string]string{"pkg/demo/rebar.config.script": "CONFIG.\n"}, "a b"},
		{"erlc_opts", "erlang_app(name = \"demo\", erlc_opts = [\"-DX=1\"])\n", nil, "a"},
		{"erlc_opts that undefines", "erlang_app(name = \"demo\", erlc_opts = [\"-DX\", \"-UX\"])\n", nil, "a b"},
		{"erlc_opts with a term", "erlang_app(name = \"demo\", erlc_opts = [\"+{d,'X'}\"])\n", nil, "a b"},
		{"erlc_opts from a variable", "erlang_app(name = \"demo\", erlc_opts = OPTS)\n", nil, "a b"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"pkg/demo/src/demo.erl": either}
			maps.Copy(files, tc.files)
			if got, _ := importsOf(t, AppKind, tc.build, files); got != tc.want {
				t.Errorf("the app needs %q, want %q", got, tc.want)
			}
		})
	}
}

func TestTestMacroInAnApp(t *testing.T) {
	required, optional := importsOf(t, AppKind, "", map[string]string{
		"pkg/demo/src/demo.erl": "-module(demo).\n-ifdef(TEST).\n-compile({parse_transform, pt}).\nf() -> a:f().\ng() -> z:f().\n-else.\nf() -> b:f().\n-endif.\nh() -> z:f().\n",
	})
	if required != "b pt z" || optional != "a" {
		t.Errorf("the app needs %q and may use %q, want \"b pt z\" and \"a\"", required, optional)
	}
}

func TestHeaderKeepsWhatItsIncluderMayDefine(t *testing.T) {
	required, _ := importsOf(t, AppKind, "", map[string]string{
		"pkg/demo/src/demo.erl": "-module(demo).\n",
		"pkg/demo/src/demo.hrl": "-ifndef(DEMO_HRL).\n-define(DEMO_HRL, 1).\n-ifdef(X).\n-define(CALL, a:f()).\n-else.\n-define(CALL, b:f()).\n-endif.\n-endif.\n",
	})
	if required != "a b" {
		t.Errorf("the app needs %q, want \"a b\"", required)
	}
}

func TestTestFilesHaveTestOn(t *testing.T) {
	required, _ := importsOf(t, TestKind, "", map[string]string{
		"pkg/demo/src/demo.erl":        "-module(demo).\n",
		"pkg/demo/test/demo_tests.erl": "-module(demo_tests).\n-ifdef(TEST).\n-include_lib(\"a/include/a.hrl\").\n-else.\n-include_lib(\"b/include/b.hrl\").\n-endif.\n",
	})
	if required != "app:a" {
		t.Errorf("the test needs %q, want \"app:a\"", required)
	}
}

func TestNamedAppIgnoresTurnedOffCode(t *testing.T) {
	const build = "erlang_app(\n    name = \"other\",\n    srcs = [\"src/other.erl\"],\n)\nerlang_app(\n    name = \"demo\",\n    srcs = [\"src/demo.erl\"],\n)\n"
	files := map[string]string{
		"pkg/demo/src/demo.app.src": "{application, demo, []}.\n",
		"pkg/demo/src/demo.erl":     "-module(demo).\n",
		"pkg/demo/src/other.erl":    "-module(other).\n-ifdef(X).\n-include_lib(\"q/include/q.hrl\").\nf() -> a:f().\n-else.\nf() -> b:f().\n-endif.\n-ifdef(TEST).\ng() -> d:f().\n-endif.\n",
	}
	args := fixture.Args(t, "pkg/demo", files, nil)
	args.File = fixture.DirectivesFile(t, build)
	result := NewLanguage().GenerateRules(args)
	i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Name() == "other" })
	if i < 0 {
		t.Fatalf("generated %v, want the app other kept up to date", result.Gen)
	}
	refs, _ := common.UnwrapRefImportSet(result.Imports[i])
	want := []common.ImportRef{{Spec: "b", Root: "b"}, {Spec: "d", Root: "d", Optional: true}}
	if !slices.Equal(refs, want) {
		t.Errorf("the app other needs %v, want %v", refs, want)
	}
}
