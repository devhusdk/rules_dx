package common

import (
	"maps"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

const entryRules = `
SHARED = ["//x:shared.txt"]

filegroup(
    name = "group",
    srcs = ["//x:grouped.txt"],
)

filegroup(
    name = "texts",
    srcs = glob(["*.txt"]),
)

genrule(
    name = "make",
    outs = ["made.txt"],
)
`

func entryBuild(rules, data string) string {
	return entryRules + rules + "\ndot_library(\n    name = \"demo\",\n    srcs = [\"demo.dot\"],\n    visibility = [\"//visibility:public\"],\n    data = " + data + "\n)\n"
}

func TestEntriesRemoveAnAttributeNothingIsLeftOf(t *testing.T) {
	want, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(strings.Replace(entryBuild("", "[]"), "    data = []\n", "", 1)))
	if err != nil {
		t.Fatal(err)
	}
	for _, data := range []string{`["owned.txt"]`, `["gone.txt"]`, `[]`} {
		if got, want := mergeEntries(t, entryBuild("", data), nil), string(want.Format()); got != want {
			t.Errorf("merged %s into\n%s\nwant\n%s", data, got, want)
		}
	}
}

const entryMacro = `
my_macro(name = "macro")
`

const entryComputedOutput = `
genrule(
    name = "more",
    outs = [
        "more.txt",
        "%s.txt" % NAME,
    ],
)
`

var entryFiles = map[string]string{
	"demo.dot":         "import x\n",
	"assets/deep/a.md": "",
	"new.txt":          "",
	"other.txt":        "",
	"owned.txt":        "",
	"sub/b.txt":        "",
}

func mergeEntries(t *testing.T, build string, wanted []string) string {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "demo")
	treetest.Write(t, dir, entryFiles)
	spec := dotSpec()
	info := LibraryKindInfo("data")
	spec.Kinds = map[string]rule.KindInfo{dotKind: info}
	spec.Generate = func(args language.GenerateArgs, kinds map[string]rule.KindInfo, _ Reporter) language.GenerateResult {
		r := rule.NewRule(dotKind, "demo")
		r.SetAttr("srcs", []string{"demo.dot"})
		NewEntries(args, kinds).Set(r, "data", wanted, func(entry string, kind EntryKind) bool {
			return entry == "owned.txt" || kind == MissingEntry && entry != "unowned.txt"
		})
		return language.GenerateResult{Gen: []*rule.Rule{r}, Imports: []any{nil}}
	}
	run := func(content string) string {
		file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg/demo", []byte(content))
		if err != nil {
			t.Fatal(err)
		}
		result := NewSingleLang(spec).GenerateRules(language.GenerateArgs{
			Config: &config.Config{RepoRoot: root, RepoName: "demo"},
			Dir:    dir,
			Rel:    "pkg/demo",
			File:   file,
		})
		for _, phase := range []merger.Phase{merger.PreResolve, merger.PostResolve} {
			merger.MergeFile(file, result.Empty, result.Gen, phase, spec.Kinds, nil)
		}
		return string(file.Format())
	}
	once := run(build)
	if again := run(once); again != once {
		t.Errorf("a second run changed\n%s\nto\n%s", once, again)
	}
	return once
}

func TestEntriesKeepWhatGazelleDoesNotOwn(t *testing.T) {
	unknownPath := strings.Repeat("n", 300) + ".txt"
	cases := map[string]struct {
		entry, rules string
		kind         EntryKind
		wanted       []string
		want         string
	}{
		"file":                         {entry: `"other.txt"`, kind: FileEntry, want: `"new.txt", "other.txt"`},
		"file as a label":              {entry: `":other.txt"`, kind: FileEntry, want: `":other.txt", "new.txt"`},
		"file gazelle owns":            {entry: `"owned.txt"`, kind: FileEntry, want: `"new.txt"`},
		"file gazelle owns and wants":  {entry: `"owned.txt"`, kind: FileEntry, wanted: []string{"owned.txt"}, want: `"owned.txt"`},
		"wanted file as a label":       {entry: `":new.txt"`, kind: FileEntry, want: `":new.txt"`},
		"wanted file by package":       {entry: `"//pkg/demo:new.txt"`, kind: FileEntry, want: `"//pkg/demo:new.txt"`},
		"wanted file by repository":    {entry: `"@demo//pkg/demo:new.txt"`, kind: FileEntry, want: `"@demo//pkg/demo:new.txt"`},
		"directory":                    {entry: `"assets"`, kind: DirectoryEntry, want: `"assets", "new.txt"`},
		"directory with a wanted file": {entry: `"assets"`, kind: DirectoryEntry, wanted: []string{"assets/deep/a.md", "sub/b.txt"}, want: `"assets", "sub/b.txt"`},
		"package label":                {entry: `"//banner"`, kind: LabelEntry, want: `"//banner", "new.txt"`},
		"file label":                   {entry: `"//x:y.txt"`, kind: LabelEntry, want: `"//x:y.txt", "new.txt"`},
		"label of another repository":  {entry: `"@other//x:y.txt"`, kind: LabelEntry, want: `"@other//x:y.txt", "new.txt"`},
		"rule":                         {entry: `":group"`, kind: LabelEntry, want: `":group", "new.txt"`},
		"bare rule name":               {entry: `"group"`, kind: LabelEntry, want: `"group", "new.txt"`},
		"rule with a wanted file":      {entry: `":texts"`, kind: LabelEntry, want: `":texts"`},
		"rule with a wanted output":    {entry: `":make"`, kind: LabelEntry, wanted: []string{"made.txt"}, want: `":make"`},
		"label of an unknown target":   {entry: `":unknown"`, kind: LabelEntry, want: `":unknown", "new.txt"`},
		"declared output":              {entry: `"made.txt"`, kind: GeneratedEntry, want: `"made.txt", "new.txt"`},
		"declared output as a label":   {entry: `":made.txt"`, kind: GeneratedEntry, want: `":made.txt", "new.txt"`},
		"possible output of a macro":   {entry: `"gone.txt"`, rules: entryMacro, kind: MissingEntry, want: `"gone.txt", "new.txt"`},
		"possible output of a rule":    {entry: `"gone.txt"`, rules: entryComputedOutput, kind: MissingEntry, want: `"gone.txt", "new.txt"`},
		"missing file":                 {entry: `"gone.txt"`, kind: MissingEntry, want: `"new.txt"`},
		"missing file nobody owns":     {entry: `"unowned.txt"`, kind: MissingEntry, want: `"new.txt", "unowned.txt"`},
		"missing file marked keep":     {entry: "\"gone.txt\",  # keep\n", kind: KeptEntry, want: "\"gone.txt\",  # keep\n\"new.txt\""},
		"owned file marked keep":       {entry: "\"owned.txt\",  # keep\n", kind: KeptEntry, want: "\"new.txt\",\n\"owned.txt\",  # keep\n"},
		"constant marked keep":         {entry: "SHARED[0],  # keep\n", kind: KeptEntry, want: "SHARED[0],  # keep\n\"new.txt\""},
		"constant":                     {entry: `SHARED[0]`, kind: ComputedEntry, want: `SHARED[0]`},
		"nothing to add":               {entry: `"//banner"`, kind: LabelEntry, wanted: []string{}, want: `"//banner"`},
		"file below another file":      {entry: `"other.txt/gone.txt"`, kind: MissingEntry, want: `"new.txt"`},
		"path that cannot be checked":  {entry: `"` + unknownPath + `"`, kind: UnknownEntry, want: `"new.txt", "` + unknownPath + `"`},
	}
	const selected = ` + select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`
	for _, name := range slices.Sorted(maps.Keys(cases)) {
		tc := cases[name]
		if tc.wanted == nil {
			tc.wanted = []string{"new.txt"}
		}
		for form, suffix := range map[string]string{"plain": "", "select": selected} {
			t.Run(name+"/"+form, func(t *testing.T) {
				data := func(entries string) string {
					return entryBuild(tc.rules, "["+entries+"]"+suffix)
				}
				want, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(data(tc.want)))
				if err != nil {
					t.Fatal(err)
				}
				if got, want := mergeEntries(t, data(tc.entry), tc.wanted), string(want.Format()); got != want {
					t.Errorf("merged\n%s\nwant\n%s", got, want)
				}
			})
		}
		t.Run(name+"/kind", func(t *testing.T) {
			dir := t.TempDir()
			treetest.Write(t, dir, entryFiles)
			file, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(entryRules+tc.rules+"\nx = ["+tc.entry+"]\n"))
			if err != nil {
				t.Fatal(err)
			}
			entries := NewEntries(language.GenerateArgs{Config: &config.Config{RepoName: "demo"}, Dir: dir, Rel: "pkg/demo", File: file}, nil)
			item := MustAs[*build.ListExpr](MustAs[*build.AssignExpr](file.File.Stmt[len(file.File.Stmt)-1]).RHS).List[0]
			if got := entries.Classify(item); got != tc.kind {
				t.Errorf("Classify(%s) = %s, want %s", strings.TrimSpace(tc.entry), got, tc.kind)
			}
		})
	}
}

func TestEntriesLeaveOutWhatTheListAlreadyProvides(t *testing.T) {
	for data, want := range map[string]string{
		`select({"//os:windows": ["new.txt"], "//conditions:default": []})`:               `select({"//os:windows": ["new.txt"], "//conditions:default": []})`,
		`["gone.txt"] + select({"//os:windows": [":texts"], "//conditions:default": []})`: `select({"//os:windows": [":texts"], "//conditions:default": []})`,
		`select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`:           `["new.txt"] + select({"//os:windows": ["//x:win.txt"], "//conditions:default": []})`,
		`glob(["*.md"])`:             `glob(["*.md"])`,
		`["a.txt"] + glob(["*.md"])`: `["a.txt"] + glob(["*.md"])`,
		"[\"gone.txt\"],  # keep":    "[\"gone.txt\"],  # keep",
	} {
		t.Run(data, func(t *testing.T) {
			wanted, err := rule.LoadData("BUILD.bazel", "pkg/demo", []byte(entryBuild("", want)))
			if err != nil {
				t.Fatal(err)
			}
			if got, formatted := mergeEntries(t, entryBuild("", data), []string{"new.txt"}), string(wanted.Format()); got != formatted {
				t.Errorf("merged\n%s\nwant\n%s", got, formatted)
			}
		})
	}
}

func TestOmittedDefault(t *testing.T) {
	for _, tc := range []struct {
		kind, attr, value string
		want              bool
	}{
		{"typescript_library", "tsconfig", `"//:tsconfig"`, true},
		{"typescript_library", "tsconfig", `"//:tsconfig",  # keep`, false},
		{"typescript_library", "tsconfig", `"//web:tsconfig"`, false},
		{"typescript_library", "declaration", "False", false},
		{"javascript_test", "node_modules", `"//web:node_modules"`, false},
		{"svelte_test", "node_modules", `"//:node_modules"`, false},
		{"svelte_test", "package_json", `"//:package_json"`, false},
		{"svelte_library", "tsconfig", `"//:tsconfig"`, false},
	} {
		file, err := rule.LoadData("BUILD.bazel", "", []byte(tc.kind+"(\n    name = \"demo\",\n    "+tc.attr+" = "+tc.value+"\n)\n"))
		if err != nil {
			t.Fatal(err)
		}
		if got := OmittedDefault(file.Rules[0], tc.attr); got != tc.want {
			t.Errorf("%s %s = %s: OmittedDefault = %v, want %v", tc.kind, tc.attr, tc.value, got, tc.want)
		}
	}
}

func TestSameAttrs(t *testing.T) {
	want := rule.NewRule("app", "generated")
	want.SetAttr("entry", ":demo")
	want.SetAttr("platforms", []string{"ios", "mac"})
	want.SetAttr("testonly", true)
	for _, tc := range []struct {
		name, attrs string
		want        bool
	}{
		{"equal", "entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n testonly = True", true},
		{"wrapped list in another order of attributes", "testonly = True,\n platforms = [\n  \"ios\",\n  \"mac\",\n ],\n entry = \":demo\"", true},
		{"another value", "entry = \":other\",\n platforms = [\"ios\", \"mac\"],\n testonly = True", false},
		{"another item", "entry = \":demo\",\n platforms = [\"ios\"],\n testonly = True", false},
		{"a list with a select", "entry = \":demo\",\n platforms = [\"ios\", \"mac\"] + select({}),\n testonly = True", false},
		{"one attribute less", "entry = \":demo\",\n platforms = [\"ios\", \"mac\"]", false},
		{"one attribute more", "entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n tags = [],\n testonly = True", false},
		{"a default written out", "size = \"small\",\n entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n testonly = True", true},
		{"a kept default", "size = \"small\",  # keep\n entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n testonly = True", false},
		{"another value than the default", "size = \"large\",\n entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n testonly = True", false},
		{"kept attribute", "entry = \":demo\",  # keep\n platforms = [\"ios\", \"mac\"],\n testonly = True", false},
		{"commented attribute", "entry = \":demo\",  # the demo\n platforms = [\"ios\", \"mac\"],\n testonly = True", false},
		{"commented item", "entry = \":demo\",\n platforms = [\n  # phones\n  \"ios\",\n  \"mac\",\n ],\n testonly = True", false},
		{"comment at the end of a list", "entry = \":demo\",\n platforms = [\n  \"ios\",\n  \"mac\",\n  # no tv\n ],\n testonly = True", false},
		{"comment at the end of the rule", "entry = \":demo\",\n platforms = [\"ios\", \"mac\"],\n testonly = True,\n # done", false},
		{"kept item", "entry = \":demo\",\n platforms = [\n  \"ios\",  # keep\n  \"mac\",\n ],\n testonly = True", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			file, err := rule.LoadData("BUILD.bazel", "", []byte("app(\n name = \"mine\",\n "+tc.attrs+"\n)\n"))
			if err != nil {
				t.Fatal(err)
			}
			if got := SameAttrs(file, file.Rules[0], want); got != tc.want {
				t.Errorf("SameAttrs = %v, want %v", got, tc.want)
			}
		})
	}
}
