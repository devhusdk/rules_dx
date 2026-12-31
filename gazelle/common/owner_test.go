package common

import (
	"cmp"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

var ownedKinds = map[string]rule.KindInfo{"go_binary": LibraryKindInfo(), "go_library": LibraryKindInfo(), "go_test": LibraryKindInfo(), "go_files": {}}

func ownerArgs(t *testing.T, build string, files map[string]string) language.GenerateArgs {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg")
	if err := os.Mkdir(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	regular := []string{"a.go", "b.go"}
	for _, name := range regular {
		dotFile(t, dir, name, "package a\n")
	}
	for name, content := range files {
		dotFile(t, dir, name, content)
	}
	file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	c := config.New()
	c.RepoRoot, c.RepoName, c.ValidBuildFileNames = root, "demo", config.DefaultValidBuildFileNames
	c.ModuleToApparentName = func(module string) string { return map[string]string{"rules_go": "io_go", "rules_dx": "dx"}[module] }
	return language.GenerateArgs{Config: c, Dir: dir, Rel: "pkg", File: file, RegularFiles: regular}
}

func TestPlaceable(t *testing.T) {
	const (
		ours   = "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n"
		theirs = "load(\"@rules_go//go:def.bzl\", \"go_library\")\n"
		macro  = "load(\":defs.bzl\", \"app\")\n"
	)
	both := []string{"a.go", "b.go"}
	taken := func(path, reason, rule string) []UncheckedFile {
		return []UncheckedFile{{Path: path, Reason: reason, Rule: rule}}
	}
	foreign := taken("pkg/a.go", reasonThirdParty, `go_library "x"`)
	hidden := taken("pkg/a.go", reasonUnreadable, `app "x"`)
	for _, tc := range []struct {
		name, build string
		files       map[string]string
		configure   func(c *config.Config)
		left        []string
		unchecked   []UncheckedFile
	}{
		{name: "no owner", build: ours, left: both},
		{name: "our rule", build: ours + `go_library(name = "x", srcs = ["a.go"])`, left: both},
		{name: "our rule by another repo name", build: `load("@dx//go:defs.bzl", "go_library")
go_library(name = "x", srcs = ["a.go"])`, left: both},
		{name: "our rule inside rules_dx", build: macro + `load("//go:defs.bzl", "go_fuzz_test")
go_fuzz_test(name = "x", srcs = ["a.go"])
app(name = "y", files = ["a.go"])`, files: map[string]string{
			"../go/defs.bzl": "go_fuzz_test = rule(implementation = _impl)\n",
		}, configure: func(c *config.Config) { c.RepoName = rulesDxModule }, left: both},
		{name: "our rule with one source and its interface", build: ours + macro + `go_library(name = "x", src = "a.go", sig = "b.go")
app(name = "y", files = ["a.go", "b.go"])`, left: both},
		{name: "rule of another project", build: theirs + `go_library(name = "x", srcs = ["a.go"])`, left: []string{"b.go"}, unchecked: foreign},
		{name: "rule of another project by another repo name", build: `load("@io_go//go:def.bzl", "go_library")
go_library(name = "x", srcs = ["a.go"])`, left: []string{"b.go"}, unchecked: foreign},
		{name: "renamed rule of another project", build: `load("@rules_go//go:def.bzl", go_lib = "go_library")
go_lib(name = "x", srcs = ["a.go"])`, left: []string{"b.go"}, unchecked: taken("pkg/a.go", reasonThirdParty, `go_lib "x"`)},
		{name: "a label and a path name one file", build: theirs + `go_library(name = "x", srcs = ["//pkg:a.go", ":b.go"])`, unchecked: []UncheckedFile{
			{Path: "pkg/a.go", Reason: reasonThirdParty, Rule: `go_library "x"`},
			{Path: "pkg/b.go", Reason: reasonThirdParty, Rule: `go_library "x"`},
		}},
		{name: "data does not own", build: theirs + `go_library(name = "x", data = ["a.go"], embedsrcs = ["b.go"])`, left: both},
		{name: "ours and theirs", build: theirs + `load("@rules_dx//go:defs.bzl", "go_test")
go_library(name = "x", srcs = ["a.go"])
go_test(name = "y", srcs = ["a.go"])`, left: both},
		{name: "map_kind to a rule of another project", build: theirs + `go_library(name = "x", srcs = ["a.go"])`, configure: func(c *config.Config) {
			c.KindMap = map[string]config.MappedKind{"go_library": {FromKind: "go_library", KindName: "go_library", KindLoad: "@rules_go//go:def.bzl"}}
		}, left: both},
		{name: "map_kind to a new name", build: `load("//tools:defs.bzl", "my_go_library")
my_go_library(name = "x", srcs = ["a.go"])`, configure: func(c *config.Config) {
			c.KindMap = map[string]config.MappedKind{"go_library": {FromKind: "go_library", KindName: "my_go_library", KindLoad: "//tools:defs.bzl"}}
		}, left: both},
		{name: "alias_kind", build: `load("//tools:defs.bzl", "my_go_library")
my_go_library(name = "x", srcs = ["a.go"])`, configure: func(c *config.Config) {
			c.AliasMap = map[string]string{"my_go_library": "go_library"}
		}, left: both},
		{name: "not an owner", build: `load("@rules_pkg//pkg:zip.bzl", "pkg_zip")
exports_files(["a.go"])
filegroup(name = "x", srcs = ["a.go", "b.go"])
genrule(name = "y", srcs = ["a.go"], outs = ["o"], cmd = "")`, left: both},
		{name: "an unchecked filegroup of another project", build: `load("@ext//tools:defs.bzl", "filegroup")
filegroup(name = "x", srcs = ["a.go"], tags = ["no-format", "no-lint", "no-typecheck"])`, left: both, unchecked: taken("pkg/a.go", reasonThirdParty, `filegroup "x"`)},
		{name: "a kind dx writes nothing into", build: macro + `load("//tools:defs.bzl", "go_files")
go_files(name = "y", srcs = ["a.go"])
app(name = "x", files = ["a.go"])`, left: []string{"b.go"}, unchecked: hidden},
		{name: "unknown rule of another project", build: `load("@rules_pkg//pkg:zip.bzl", "pkg_zip")
pkg_zip(name = "x", srcs = ["a.go"])`, left: both, unchecked: taken("pkg/a.go", reasonThirdParty, `pkg_zip "x"`)},
		{name: "an unknown rule and a rule of another project", build: theirs + `load("@rules_pkg//pkg:zip.bzl", "pkg_zip")
pkg_zip(name = "z", srcs = ["a.go"])
go_library(name = "x", srcs = ["a.go"])`, left: []string{"b.go"}, unchecked: foreign},
		{name: "constant", build: theirs + `SRCS = ["a.go"]
go_library(name = "x", srcs = SRCS)`, left: []string{"b.go"}, unchecked: foreign},
		{name: "glob", build: theirs + `go_library(name = "x", srcs = glob(["*.go"], exclude = ["b.go"]))`, left: []string{"b.go"}, unchecked: foreign},
		{name: "select", build: theirs + `go_library(name = "x", srcs = select({"//os:linux": ["a.go"], "//conditions:default": ["b.go"]}))`, unchecked: []UncheckedFile{
			{Path: "pkg/a.go", Reason: reasonThirdParty, Rule: `go_library "x"`},
			{Path: "pkg/b.go", Reason: reasonThirdParty, Rule: `go_library "x"`},
		}},
		{name: "macro around our rule", build: macro + `app(name = "x", files = ["a.go"])`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ndef app(name, files):\n    go_library(name = name, srcs = files)\n",
		}, left: []string{"b.go"}},
		{name: "a config rule", build: `load("@rules_dx//core:defs.bzl", "dx_tool_config")
dx_tool_config(name = "x", src = "a.go", tool = "ruff")`, left: both},
		{name: "macro around a config rule", build: macro + `app(name = "x", file = "a.go")`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//core:defs.bzl\", \"dx_tool_config\")\n\ndef app(name, file):\n    dx_tool_config(name = name, src = file, tool = \"ruff\")\n",
		}, left: []string{"b.go"}},
		{name: "macro around a rule of another project", build: macro + `app(name = "x", files = ["a.go"])`, files: map[string]string{
			"defs.bzl": "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef app(name, files):\n    go_library(name = name + \"_lib\", srcs = files)\n",
		}, left: []string{"b.go"}, unchecked: foreign},
		{name: "macro with its own file name", build: macro + `app(name = "a")`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ndef app(name, **kwargs):\n    go_library(name = name, srcs = [name + \".go\"], **kwargs)\n",
		}, left: []string{"b.go"}},
		{name: "symbolic macro", build: macro + `app(name = "x", files = ["a.go"])`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ndef _app(name, visibility, files):\n    go_library(name = name, srcs = files)\n\napp = macro(implementation = _app, attrs = {\"files\": attr.label_list()})\n",
		}, left: []string{"b.go"}},
		{name: "symbolic macro with a default", build: macro + `app(name = "x")`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ndef _app(name, visibility, files):\n    go_library(name = name, srcs = files)\n\napp = macro(implementation = _app, attrs = {\"files\": attr.label_list(default = [\"a.go\"])})\n",
		}, left: []string{"b.go"}},
		{name: "missing macro file", build: macro + `app(name = "x", files = ["a.go"], data = ["b.go"])`, left: []string{"b.go"}, unchecked: hidden},
		{name: "macro that computes its sources", build: macro + `app(name = "x", files = ["a.go"])`, files: map[string]string{
			"defs.bzl": "load(\"@rules_dx//go:defs.bzl\", \"go_library\")\n\ndef app(name, files):\n    go_library(name = name, srcs = [f.upper() for f in files])\n",
		}, left: []string{"b.go"}, unchecked: hidden},
		{name: "our rule with unreadable sources", build: ours + `go_library(name = "x", srcs = ["a.go"] + find())`, left: both, unchecked: taken("pkg/BUILD.bazel", reasonUnreadableTarget, `go_library "x"`)},
		{name: "a loop over our rule with unreadable sources", build: ours + `[go_library(name = n, srcs = find(n)) for n in ["x"]]`, left: both, unchecked: taken("pkg/BUILD.bazel", reasonUnreadableTarget, "a go_library")},
		{name: "our rule over a filegroup with unreadable sources", build: ours + `filegroup(name = "files", srcs = find())
go_library(name = "x", srcs = [":files"])`, left: both},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := ownerArgs(t, tc.build+"\n", tc.files)
			if tc.configure != nil {
				tc.configure(args.Config)
			}
			TakeUncheckedFiles()
			if left := Placeable(args, ownedKinds, both); !slices.Equal(left, tc.left) {
				t.Errorf("left = %q, want %q", left, tc.left)
			}
			NoticeUncheckedFiles(args)
			if unchecked := TakeUncheckedFiles(); !slices.Equal(unchecked, tc.unchecked) {
				t.Errorf("unchecked = %q, want %q", unchecked, tc.unchecked)
			}
		})
	}
}

func TestMappedMacrosClaimOnlyPlainTargets(t *testing.T) {
	const (
		srcs   = "srcs = [\"a.go\"]"
		create = "    _lib(name = name, **kwargs)\n"
		second = "_lib(name = name + \"_b\", srcs = [\"b.go\"])\n"
		glob   = "srcs = native.glob([\"*.go\"])"
	)
	written, both := []string{"a.go"}, []string{"a.go", "b.go"}
	for _, tc := range []struct {
		name, attrs, body string
		want              []string
	}{
		{"literal sources", srcs, create + "    " + second, both},
		{"a literal name", srcs, create + "    _lib(name = \"other\", srcs = [\"b.go\"])\n", both},
		{"joined sources", srcs, "    _lib(name = \"%s_b\" % name, srcs = [name + \".go\"])\n", both},
		{"formatted sources", srcs, "    _lib(name = \"{}_b\".format(name), srcs = [\"%s.go\" % name])\n", both},
		{"other attributes that cannot be read", srcs, "    _lib(name = name + \"_b\", srcs = [\"b.go\"], tags = kwargs.get(\"tags\"), **kwargs)\n", both},
		{"one source that cannot be read", srcs, "    _lib(name = name + \"_b\", srcs = [\"b.go\", kwargs[\"main\"]])\n", written},
		{"a glob", srcs, create + "    _lib(name = name + \"_all\", " + glob + ")\n", written},
		{"a glob in place of the sources", srcs, "    kwargs.pop(\"srcs\")\n    _lib(name = name, " + glob + ", **kwargs)\n", written},
		{"a glob on a negated comparison", srcs, "    if not kwargs.get(\"srcs\") == None:\n        kwargs[\"srcs\"] = native.glob([\"*.go\"])\n" + create, written},
		{"a source or none", srcs, "    _lib(name = name + \"_b\", src = \"b.go\" if kwargs.get(\"test\") else None)\n", written},
		{"another call for the target itself", srcs, "    _lib(name = name, srcs = [\"b.go\"])\n", written},
		{"a condition", srcs, "    if True:\n        " + second, written},
		{"a loop", srcs, "    for _ in [1]:\n        " + second, written},
		{"a comprehension", srcs, "    [_lib(name = src, srcs = [src]) for src in [\"b.go\"]]\n", written},
		{"a conditional source", srcs, "    _lib(name = name + \"_b\", srcs = [\"b.go\"] if kwargs else [])\n", written},
		{"after a return", srcs, "    if kwargs:\n        return\n    " + second, written},
		{"a changed name", srcs, "    name = name + \"_x\"\n    " + second, written},
		{"a parameter in place of the rule", srcs, "    _lib = kwargs.pop(\"rule\")\n    " + second, written},
		{"sources that cannot be read", "srcs = find()", create + "    _lib(name = name + \"_all\", " + glob + ")\n", nil},
		{"attributes that cannot be read", "**find()", "    _lib(name = name, " + glob + ", **kwargs)\n", nil},
		{"files that are always loaded", "autoload_files = [\"a.go\"]", "    _lib(name = name, " + glob + ", **kwargs)\n", nil},
		{"no sources", "", "    _lib(name = name, " + glob + ", **kwargs)\n", both},
		{"an empty list", "srcs = []", "    kwargs.pop(\"srcs\")\n    _lib(name = name, " + glob + ", **kwargs)\n", both},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if claimed := mappedClaims(t, "app", "//pkg:defs.bzl", tc.attrs, map[string]string{
				"defs.bzl": "load(\"@rules_go//go:def.bzl\", _lib = \"go_library\")\n\ndef app(name, **kwargs):\n" + tc.body,
			}); !slices.Equal(claimed, tc.want) {
				t.Errorf("claimed = %q, want %q", claimed, tc.want)
			}
		})
	}
}

func TestMappedSymbolicMacroDefaultsBelongToItsPackage(t *testing.T) {
	const content = "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef _app(name, visibility, srcs):\n    go_library(name = name, srcs = srcs)\n\napp = macro(implementation = _app, attrs = {\"srcs\": attr.%s(default = [\"b.go\"])})\n"
	for _, tc := range []struct {
		name, macro, file, load, attr string
		want                          []string
	}{
		{"a label of another package", "app", "../tools/defs.bzl", "//tools:defs.bzl", "label_list", nil},
		{"a label of the same package", "app", "defs.bzl", "//pkg:defs.bzl", "label_list", []string{"b.go"}},
		{"a string", "app", "../tools/defs.bzl", "//tools:defs.bzl", "string_list", []string{"b.go"}},
		{"a label of another package in an unmapped macro", "other", "../tools/defs.bzl", "//tools:defs.bzl", "label_list", []string{"b.go"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if claimed := mappedClaims(t, tc.macro, tc.load, "", map[string]string{tc.file: strings.Replace(content, "%s", tc.attr, 1)}); !slices.Equal(claimed, tc.want) {
				t.Errorf("claimed = %q, want %q", claimed, tc.want)
			}
		})
	}
}

func TestMappedAliasIsDecidedByItsAttributes(t *testing.T) {
	args := ownerArgs(t, "# gazelle:map_kind app strict //pkg:defs.bzl\n\nload(\"//pkg:defs.bzl\", \"app\")\n\napp(name = \"b\", srcs = [\"a.go\"])\n", map[string]string{
		"defs.bzl": "load(\"@rules_go//go:def.bzl\", _lib = \"go_library\")\n\ndef app(name, **kwargs):\n    _lib(name = name, **kwargs)\n    _lib(name = name + \"_b\", srcs = [\"b.go\"])\n",
	})
	args.Config.KindMap = map[string]config.MappedKind{"app": {FromKind: "app", KindName: "strict", KindLoad: "//pkg:defs.bzl"}}
	args.Config.AliasMap = map[string]string{"app": "go_library"}
	if claimed, want := claims(args), []string{"a.go"}; !slices.Equal(claimed, want) {
		t.Errorf("claimed = %q, want %q", claimed, want)
	}
}

func mappedClaims(t *testing.T, macro, load, attrs string, files map[string]string) []string {
	t.Helper()
	args := ownerArgs(t, "# gazelle:map_kind go_library "+macro+" "+load+"\n\nload(\""+load+"\", \"app\")\n\napp(name = \"b\", "+attrs+")\n", files)
	args.Config.KindMap = map[string]config.MappedKind{"go_library": {FromKind: "go_library", KindName: macro, KindLoad: load}}
	return claims(args)
}

func claims(args language.GenerateArgs) (claimed []string) {
	args.Config.MapsKinds = true
	FollowMappedMacros(args.Config, args.File)
	owners := FileOwners(args, ownedKinds)
	for _, name := range args.RegularFiles {
		if len(owners.files[name]) > 0 {
			claimed = append(claimed, name)
		}
	}
	return claimed
}

func TestOwnersLeaveOutBundleRules(t *testing.T) {
	const build = "load(\"@rules_dx//vue:defs.bzl\", \"vue_build\")\nvue_build(name = \"site\", srcs = [\"a.go\"])\n"
	if got := FileOwners(ownerArgs(t, build, nil), ownedKinds).Of("a.go"); len(got) != 0 {
		t.Errorf("a bundle rule checks none of its sources, but owns a.go: %v", got)
	}
}

func TestOwnersChoose(t *testing.T) {
	const load = "load(\"@rules_dx//go:defs.bzl\", \"go_library\", \"go_test\")\n"
	for _, tc := range []struct{ name, build, want, message string }{
		{name: "none", build: `go_test(name = "t", srcs = ["a.go"])`},
		{name: "one", build: `go_library(name = "x", srcs = ["a.go"])`, want: "x"},
		{name: "the conventional name wins a tie", build: `go_library(name = "x", srcs = ["a.go"])
go_library(name = "pkg", srcs = ["a.go"])`, want: "pkg"},
		{name: "a tie without it", build: `go_library(name = "y", srcs = ["a.go"])
go_library(name = "x", srcs = ["a.go"])`, message: "a.go is in go_library targets x, y, and none is named pkg; keep it in one, or give one that name"},
		{name: "files in several targets", build: `go_library(name = "y", srcs = ["a.go"])
go_library(name = "x", srcs = ["b.go"])`, message: "a.go, b.go are in go_library targets x, y, and none is named pkg; keep them in one, or give one that name"},
		{name: "files in several targets with the conventional name", build: `go_library(name = "x", srcs = ["a.go"])
go_library(name = "pkg", srcs = ["b.go"])`, want: "pkg"},
	} {
		got, err := FileOwners(ownerArgs(t, load+tc.build+"\n", nil), ownedKinds).Choose([]string{"a.go", "b.go"}, "go_library", "pkg")
		message := ""
		if err != nil {
			message = err.Error()
		}
		if got != tc.want || message != tc.message {
			t.Errorf("%s: got %q, %q, want %q, %q", tc.name, got, message, tc.want, tc.message)
		}
	}
}

func TestOwnersDependency(t *testing.T) {
	const (
		zip    = "load(\"@rules_pkg//pkg:zip.bzl\", \"pkg_zip\")\npkg_zip(name = \"zip\", srcs = [\"a.go\"])\n"
		theirs = "load(\"@rules_go//go:def.bzl\", \"go_library\", \"go_test\", go_lib = \"go_library\")\n"
		macro  = "load(\":defs.bzl\", \"app\")\n"
	)
	for _, tc := range []struct{ name, build, defs, want, message string }{
		{name: "a rule that is no library comes first", build: zip + theirs + `go_library(name = "x", srcs = ["a.go"])`, want: "x"},
		{name: "a test comes first", build: theirs + `go_test(name = "t", srcs = ["a.go"])
go_library(name = "x", srcs = ["a.go"])`, want: "x"},
		{name: "a library loaded by another name", build: theirs + `go_test(name = "t", srcs = ["a.go"])
go_lib(name = "x", srcs = ["a.go"])`, want: "x"},
		{name: "a library in a macro has its own name", build: macro + `app(name = "x")`, defs: "load(\"@rules_go//go:def.bzl\", \"go_library\")\n\ndef app(name):\n    go_library(name = name + \"_lib\", srcs = [\"a.go\"])\n", want: "x_lib"},
		{name: "a call dx cannot read", build: zip + macro + `app(name = "x", files = ["a.go"])`, want: "x"},
		{name: "a library before a call dx cannot read", build: theirs + macro + `app(name = "y", files = ["a.go"])
go_library(name = "x", srcs = ["a.go"])`, want: "x"},
		{name: "the conventional name wins a tie", build: theirs + `go_library(name = "x", srcs = ["a.go"])
go_library(name = "pkg", srcs = ["a.go"])`, want: "pkg"},
		{name: "a tie", build: zip + theirs + `go_library(name = "y", srcs = ["a.go"])
go_library(name = "x", srcs = ["a.go"])`, message: "a.go is in go_library targets x, y, and none is named pkg; keep it in one, or give one that name"},
		{name: "no library", build: theirs + `go_test(name = "t", srcs = ["a.go"])`, message: `a.go is in go_test "t", and no other target can depend on that; add a go_library that lists it`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{}
			if tc.defs != "" {
				files["defs.bzl"] = tc.defs
			}
			got, err := FileOwners(ownerArgs(t, tc.build+"\n", files), ownedKinds).Dependency("a.go", "pkg", "go_library")
			message := ""
			if err != nil {
				message = err.Error()
			}
			if got != tc.want || message != tc.message {
				t.Errorf("got %q, %q, want %q, %q", got, message, tc.want, tc.message)
			}
		})
	}
}

func TestOwnersOfCrate(t *testing.T) {
	const (
		external = "load(\"@my_rules//:defs.bzl\", \"check\")\n"
		theirs   = "load(\"@rules_go//go:def.bzl\", \"go_test\")\n"
		macro    = "load(\":defs.bzl\", \"app\")\n"
	)
	files := map[string]string{"defs.bzl": external + "\ndef app(name, lib):\n    check(name = name + \"_check\", crate = lib)\n"}
	for _, tc := range []struct {
		name, build, covered string
		owned, same          bool
	}{
		{name: "our rule", build: `go_test(name = "x", crate = ":lib")`, owned: true},
		{name: "a rule of the same kind", build: theirs + `go_test(name = "y", crate = ":lib")`, owned: true, same: true},
		{name: "a rule of the same name", build: external + `check(name = "x", crate = ":lib")`, owned: true, same: true},
		{name: "a rule of another kind and name", build: external + `check(name = "y", crate = ":lib")`, owned: true},
		{name: "a crate by its canonical label", build: `go_test(name = "x", crate = "@@//pkg:lib")`, owned: true},
		{name: "a macro that makes the name", build: macro + `app(name = "x", lib = ":lib")`, covered: "x_check", owned: true, same: true},
		{name: "a macro of the same name", build: macro + `app(name = "x", lib = ":lib")`, owned: true, same: true},
		{name: "a loop that makes the name", build: external + `[check(name = n, crate = ":lib") for n in ["x"]]`, owned: true, same: true},
		{name: "another crate", build: theirs + `go_test(name = "x", crate = ":other")`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			owners := FileOwners(ownerArgs(t, tc.build+"\n", files), ownedKinds)
			found := owners.OfCrate("lib")
			covers := slices.ContainsFunc(found, func(owner Owner) bool { return owner.Covers("go_test", cmp.Or(tc.covered, "x")) })
			if len(found) > 0 != tc.owned || covers != tc.same || len(owners.Of("lib")) != 0 {
				t.Errorf("owners = %v, covers = %v, want owned %v, covers %v", found, covers, tc.owned, tc.same)
			}
		})
	}
}

func TestOwnersAreSharedOnlyBetweenKindsThatReadABuildFileAlike(t *testing.T) {
	args := ownerArgs(t, "load(\"@rules_go//go:def.bzl\", \"go_library\")\nwrapped(name = \"x\", srcs = [\"a.go\"])\n", nil)
	args.Config.AliasMap = map[string]string{}
	CacheDirs(args.Config)
	plain := map[string]rule.KindInfo{"wrapped": {}}
	written := map[string]rule.KindInfo{"wrapped": LibraryKindInfo()}
	first := FileOwners(args, plain)
	if again := FileOwners(args, map[string]rule.KindInfo{"wrapped": {}}); again != first {
		t.Errorf("the same kinds read the BUILD file twice")
	}
	if len(first.Of("a.go")) != 0 {
		t.Errorf("a kind that writes no attribute owns %v", first.Of("a.go"))
	}
	if owners := FileOwners(args, written).Of("a.go"); len(owners) != 1 || !owners[0].Ours() {
		t.Errorf("a kind that writes attributes owns %v, want one of ours", owners)
	}
}
