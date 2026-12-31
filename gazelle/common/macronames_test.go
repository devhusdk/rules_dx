package common

import (
	"maps"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const (
	namesHeader = "# gazelle:map_kind go_library app //pkg:defs.bzl\n\n"
	namesLoad   = "load(\"//pkg:defs.bzl\", \"app\")\n\n"
	namesMacro  = "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef app(name, **kwargs):\n"
)

func namesArgs(t *testing.T, build string, files map[string]string) language.GenerateArgs {
	t.Helper()
	args := ownerArgs(t, namesHeader+build, files)
	args.Config.MapsKinds = true
	args.Config.KindMap = map[string]config.MappedKind{"go_library": {FromKind: "go_library", KindName: "app", KindLoad: "//pkg:defs.bzl"}}
	args.Config.Exts[dirCacheKey] = &dirCache{values: map[cacheKey]any{}}
	FollowMappedMacros(args.Config, args.File)
	return args
}

func TestNamesAMappedMacroDeclares(t *testing.T) {
	const second = "go_library(name = name + \"_b\")\n"
	for _, tc := range []struct {
		name, defs string
		more       map[string]string
		want       []string
	}{
		{name: "added text", defs: namesMacro + "    " + second, want: []string{"own_b"}},
		{name: "text before", defs: namesMacro + "    go_library(name = \"b_\" + name)\n", want: []string{"b_own"}},
		{name: "text on both sides", defs: namesMacro + "    go_library(name = \"b_\" + name + \"_c\")\n", want: []string{"b_own_c"}},
		{name: "a percent template", defs: namesMacro + "    go_library(name = \"%s_b\" % name)\n", want: []string{"own_b"}},
		{name: "a format template", defs: namesMacro + "    go_library(name = \"{}_b\".format(name))\n", want: []string{"own_b"}},
		{name: "a format template with keys", defs: namesMacro + "    go_library(name = \"{own}_{}\".format(\"b\", own = name))\n", want: []string{"own_b"}},
		{name: "a returned call", defs: namesMacro + "    return go_library(name = name + \"_b\")\n", want: []string{"own_b"}},
		{name: "a macro called by position", defs: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef _more(base, end = \"_b\"):\n    go_library(name = base + end)\n\ndef app(name, **kwargs):\n    _more(name)\n    _more(base = name, end = \"_c\")\n    _more(name, kwargs[\"end\"])\n", want: []string{"own_b", "own_c"}},
		{name: "more values than the macro names", defs: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef _more(base, *srcs, end = \"_b\"):\n    go_library(name = base + end)\n\ndef app(name, **kwargs):\n    _more(name, \"a.go\", \"_x\")\n", want: []string{"own_b"}},
		{name: "a native rule", defs: namesMacro + "    native.genrule(name = name + \"_b\", outs = [\"b\"])\n", want: []string{"own_b"}},
		{name: "a condition", defs: namesMacro + "    if kwargs:\n        " + second},
		{name: "after a return", defs: namesMacro + "    if kwargs:\n        return\n    " + second},
		{name: "its own name", defs: namesMacro + "    go_library(name = name)\n"},
		{name: "a macro in the file", defs: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef _more(name):\n    " + second + "\ndef app(name, **kwargs):\n    _more(name = name)\n", want: []string{"own_b"}},
		{
			name: "a macro of another file", defs: "load(\":more.bzl\", more = \"both\")\n\ndef app(name, **kwargs):\n    more(name = name)\n",
			more: map[string]string{"more.bzl": "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef both(name):\n    " + second}, want: []string{"own_b"},
		},
		{name: "a symbolic macro", defs: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef _app(name, visibility):\n    " + second + "\napp = macro(implementation = _app)\n", want: []string{"own_b"}},
		{name: "a rule of the file", defs: "own_rule = rule(implementation = print)\n\ndef app(name, **kwargs):\n    own_rule(name = name + \"_b\")\n", want: []string{"own_b"}},
		{name: "a macro that calls itself", defs: namesMacro + "    app(name = name)\n    " + second, want: []string{"own_b"}},
		{name: "a value that is no text", defs: namesMacro + "    go_library(name = name + kwargs[\"suffix\"])\n"},
		{name: "a changed name", defs: namesMacro + "    name = name + \"_x\"\n    " + second},
		{name: "a name of a loop", defs: namesMacro + "    [go_library(name = name + \"_b\") for name in [\"x\"]]\n"},
		{name: "a parameter in place of the rule", defs: "def app(name, make):\n    make(name = name + \"_b\")\n"},
		{name: "a struct", defs: namesMacro + "    struct(name = name + \"_b\")\n"},
		{name: "a lookup", defs: namesMacro + "    native.existing_rule(name = name + \"_b\")\n"},
		{name: "a missing file", defs: "load(\":gone.bzl\", \"more\")\n\ndef app(name, **kwargs):\n    more(name = name + \"_b\")\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{"defs.bzl": tc.defs}
			maps.Copy(files, tc.more)
			args := namesArgs(t, namesLoad, files)
			f := newOwnerFinder(args, ownedKinds)
			f.mapped = true
			macro, found := f.mappedMacro(args.Config.KindMap["go_library"])
			if !found {
				t.Fatal("the macro is not found")
			}
			if got := f.declaredNames(macro, "own"); !slices.Equal(got, tc.want) {
				t.Errorf("declared = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestNewTargetsYieldToAMappedMacro(t *testing.T) {
	const (
		own      = namesLoad + "app(name = \"own\", srcs = [\"a.go\"])\n"
		existing = `pkg/b.go gets no go_test "own_b": existing app "own" in pkg/BUILD.bazel also declares that name; rename or delete it to get the target, or change the name in the macro`
	)
	made := func(kind, name, src string, deps ...string) *rule.Rule {
		r := rule.NewRule(kind, name)
		r.SetAttr("srcs", []string{src})
		if len(deps) > 0 {
			r.SetAttr("deps", deps)
		}
		return r
	}
	test := made("go_test", "own_b", "b.go")
	for _, tc := range []struct {
		name, build string
		other, gen  []*rule.Rule
		empty       []*rule.Rule
		want        []string
		notices     []string
	}{
		{name: "a call in the file", build: own, gen: []*rule.Rule{test}, notices: []string{existing}},
		{name: "a call through another macro", build: namesLoad + "maybe(app, name = \"own\")\n", gen: []*rule.Rule{test}, notices: []string{existing}},
		{name: "a rule that becomes a call", build: strings.ReplaceAll(own, "app", "go_library"), gen: []*rule.Rule{test}, notices: []string{existing}},
		{name: "a macro that is loaded but not called", build: namesLoad + "go_test(name = \"z\")\n", gen: []*rule.Rule{test}, want: []string{"own_b"}},
		{name: "a call that goes", build: own, gen: []*rule.Rule{test}, empty: []*rule.Rule{rule.NewRule("go_library", "own")}, want: []string{"own_b"}},
		{name: "a target in the file", build: own + "go_test(name = \"own_b\", srcs = [\"b.go\"])\n", gen: []*rule.Rule{test}, want: []string{"own_b"}},
		{
			name: "a new call", gen: []*rule.Rule{test, made("go_library", "own", "a.go")}, want: []string{"own"},
			notices: []string{`pkg/b.go gets no go_test "own_b": generated app "own" also declares that name; rename one of the files, or change the name in the macro`},
		},
		{
			name: "a new call of another language", other: []*rule.Rule{made("go_library", "own", "a.go")}, gen: []*rule.Rule{test},
			notices: []string{`pkg/b.go gets no go_test "own_b": generated app "own" also declares that name; rename one of the files, or change the name in the macro`},
		},
		{
			name: "a new call beside a target with its second name", build: "go_test(name = \"own_b\", srcs = [\"b.go\"])\n",
			gen: []*rule.Rule{made("go_library", "own", "a.go"), made("go_test", "z", "z.go", ":own")},
			notices: []string{
				`pkg/a.go gets no go_library "own": app "own" also declares "own_b", and existing go_test "own_b" in pkg/BUILD.bazel has that name; rename or delete it to get the target, or change the name in the macro`,
				`pkg/z.go gets no go_test "z": it needs go_library "own", which dx does not generate`,
			},
		},
		{
			name: "a target in the file that would need a dropped one", build: "go_test(name = \"own_b\", srcs = [\"b.go\"])\ngo_test(name = \"z\", srcs = [\"z.go\"], deps = [\":own\"])\n",
			gen: []*rule.Rule{made("go_library", "own", "a.go"), made("go_test", "own_b", "b.go", ":own"), made("go_test", "z", "z.go", ":own")}, want: []string{"z"},
			notices: []string{
				`pkg/BUILD.bazel keeps go_test "own_b" as it is: it needs go_library "own", which dx does not generate`,
				`pkg/a.go gets no go_library "own": app "own" also declares "own_b", and existing go_test "own_b" in pkg/BUILD.bazel has that name; rename or delete it to get the target, or change the name in the macro`,
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := namesArgs(t, tc.build, map[string]string{"defs.bzl": namesMacro + "    go_library(name = name, **kwargs)\n    go_library(name = name + \"_b\")\n"})
			args.OtherGen = tc.other
			TakeNamesTaken()
			result := WithoutMacroNames(args, "go", language.GenerateResult{Gen: tc.gen, Imports: make([]any, len(tc.gen)), Empty: tc.empty})
			var names, notices []string
			for _, r := range result.Gen {
				names = append(names, r.Name())
			}
			for _, notice := range TakeNamesTaken() {
				notices = append(notices, notice.Message)
			}
			if !slices.Equal(names, tc.want) || len(result.Imports) != len(names) {
				t.Errorf("targets = %q with %d imports, want %q", names, len(result.Imports), tc.want)
			}
			if !slices.Equal(notices, tc.notices) {
				t.Errorf("notices = %q, want %q", notices, tc.notices)
			}
		})
	}
}

func TestAMappedMacroThatDoesNotParseIsAnError(t *testing.T) {
	Errors.Reset()
	t.Cleanup(Errors.Reset)
	args := namesArgs(t, namesLoad+"app(name = \"own\")\n", map[string]string{"defs.bzl": "def app(\n"})
	WithoutMacroNames(args, "go", language.GenerateResult{Gen: []*rule.Rule{rule.NewRule("go_test", "own_b")}, Imports: []any{nil}})
	if failed := Errors.Take(); len(failed) != 1 || !strings.Contains(failed[0].Message, "read defs.bzl: pkg/defs.bzl:") {
		t.Errorf("errors = %+v, want one that names the file", failed)
	}
}
