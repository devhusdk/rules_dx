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

func TestMappedMacrosClaimOnlyWhatTheyCreateForCertain(t *testing.T) {
	const (
		glob     = "native.glob([\"*.go\"])"
		fallback = ":\n        srcs = " + glob + "\n"
		create   = "    _lib(name = name, srcs = srcs, **kwargs)\n"
		defaults = "    _lib(name = name, **dict({\"srcs\": " + glob + "}, **kwargs))\n"
		all      = ":\n        _lib(name = name + \"_all\", srcs = " + glob + ")\n"
	)
	written, both := []string{"a.go"}, []string{"a.go", "b.go"}
	for _, tc := range []struct {
		name, attrs, body string
		want              []string
	}{
		{"pop returns the value", "", "    srcs = kwargs.pop(\"srcs\", None)\n    if not srcs" + fallback + create, written},
		{"pop removes the key", "", "    kwargs.pop(\"srcs\")\n    if \"srcs\" not in kwargs" + all, both},
		{"pop returns the default", "", "    if kwargs.pop(\"all\", True)" + all, both},
		{"pop of a switch", "all = False", "    if kwargs.pop(\"all\", True)" + all, written},
		{"pop in the call", "", "    _lib(name = name, srcs = kwargs.pop(\"srcs\", None) or " + glob + ", **kwargs)\n", written},
		{"length of a list", "", "    srcs = kwargs.pop(\"srcs\")\n    if len(srcs) == 0" + fallback + create, written},
		{"length of a longer list", "", "    if len(kwargs[\"srcs\"] + [\"c.go\"]) > 1" + all, both},
		{"length of a dict", "", "    if len(kwargs) < 1" + all, written},
		{"length of a string", "", "    if len(name) >= 3" + all, both},
		{"unknown condition", "", "    if native.existing_rule(\"other\")" + all, written},
		{"unknown value", "", "    srcs = kwargs.pop(\"srcs\") if native.existing_rule(\"other\") else " + glob + "\n" + create, written},
		{"unknown return", "", "    if native.existing_rule(\"other\"):\n        return\n    if True" + all, written},
		{"unknown failure", "", "    if native.existing_rule(\"other\"):\n        fail(\"other\")\n    if True" + all, both},
		{"both branches", "", "    kwargs.pop(\"srcs\")\n    if native.existing_rule(\"other\"):\n        srcs = " + glob + "\n    else:\n        srcs = " + glob + "\n" + create, both},
		{"unknown condition in a loop", "", "    for src in kwargs[\"srcs\"]:\n        if src.startswith(\"b\")" + strings.ReplaceAll(all, "\n    ", "\n        "), written},
		{"loop over names", "", "    for src in [\"b\", \"c\"]:\n        _lib(name = src, srcs = [src + \".go\"])\n", both},
		{"condition on a key its branch pops", "", "    srcs = kwargs.pop(\"srcs\") if \"srcs\" in kwargs else " + glob + "\n" + create, written},
		{"operand that pops the tested key", "", "    srcs = (\"srcs\" in kwargs and kwargs.pop(\"srcs\")) or " + glob + "\n" + create, written},
		{"defaults under a changed dict", "tags = [\"x\"]", "    kwargs[\"tags\"].append(\"y\")\n" + defaults, written},
		{"defaults under a dict changed in a loop", "", "    for key in list(kwargs):\n        if key == \"tags\":\n            kwargs.pop(key)\n" + defaults, written},
		{"defaults replaced in a literal", "", "    kwargs[\"tags\"] = {native.package_name() + key: key for key in kwargs}\n    _lib(name = name, **({\"srcs\": " + glob + "} | kwargs))\n", written},
		{"pop in a filter", "", "    [_lib(name = src, srcs = [src]) for src in [\"a.go\", \"b.go\"] if kwargs.pop(\"srcs\", None)]\n", written},
		{"pop in a helper", "all = [\"b.go\"]", "    _drop(kwargs)\n    _lib(name = name, srcs = kwargs.get(\"all\"))\n\ndef _drop(attrs):\n    attrs.pop(\"all\")\n", written},
		{"pop through another name", "all = [\"b.go\"]", "    attrs = kwargs\n    attrs.pop(\"all\")\n    _lib(name = name, srcs = kwargs.get(\"all\"))\n", written},
		{"pop in a loop that cannot be read", "all = [\"b.go\"]", "    for rule in native.existing_rules():\n        [attrs.pop(\"all\") for attrs in (kwargs, {})]\n    _lib(name = name, srcs = kwargs.get(\"all\"))\n", written},
		{"another name from a loop that cannot be read", "all = [\"b.go\"]", "    attrs = {}\n    for rule in native.existing_rules():\n        attrs = kwargs\n    attrs.pop(\"all\", None)\n    _lib(name = name, srcs = kwargs.get(\"all\"))\n", written},
		{"target created on both sides", "", "    if native.existing_rule(\"other\"):\n        _lib(name = name + \"_all\", srcs = [\"b.go\"], tags = [\"x\"])\n    else:\n        _lib(name = name + \"_all\", srcs = [\"b.go\"])\n", both},
		{"filter by ending", "", "    _lib(name = name, srcs = [src for src in " + glob + " if src.endswith(\"b.go\")])\n", both},
		{"unknown comprehension", "", "    [_lib(name = src, srcs = " + glob + ") for src in kwargs[\"srcs\"] if native.existing_rule(src)]\n", written},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := ownerArgs(t, "# gazelle:map_kind go_library app //pkg:defs.bzl\n\nload(\"//pkg:defs.bzl\", \"app\")\n\napp(name = \"own\", srcs = [\"a.go\"], "+tc.attrs+")\n", map[string]string{
				"defs.bzl": "load(\"@rules_go//go:def.bzl\", _lib = \"go_library\")\n\ndef app(name, **kwargs):\n" + tc.body,
			})
			args.Config.KindMap = map[string]config.MappedKind{"go_library": {FromKind: "go_library", KindName: "app", KindLoad: "//pkg:defs.bzl"}}
			args.Config.MapsKinds = true
			FollowMappedMacros(args.Config, args.File)
			owners := FileOwners(args, ownedKinds)
			var claimed []string
			for _, name := range both {
				if len(owners.files[name]) > 0 {
					claimed = append(claimed, name)
				}
			}
			if !slices.Equal(claimed, tc.want) {
				t.Errorf("claimed = %q, want %q", claimed, tc.want)
			}
		})
	}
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
