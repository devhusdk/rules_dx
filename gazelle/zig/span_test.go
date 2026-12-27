package zig

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
)

type generatedTree struct {
	rules, builds, imports map[string]string
	refusals, notices      []string
}

func generateTwice(t *testing.T, root string, folders ...string) generatedTree {
	t.Helper()
	first := generateTree(t, root, folders)
	if second := generateTree(t, root, folders); !reflect.DeepEqual(second, first) {
		t.Errorf("a second run changed\n%+v\nto\n%+v", first, second)
	}
	return first
}

func generateTree(t *testing.T, root string, folders []string) generatedTree {
	t.Helper()
	common.TakeMissingMains()
	cfg := &config.Config{RepoRoot: root, RepoName: "demo", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}
	common.CacheDirs(cfg)
	if top := common.BuildFile(cfg, ""); top != nil {
		common.ConfigureExcludes(cfg, "", top)
	}
	tree := generatedTree{rules: make(map[string]string), builds: make(map[string]string), imports: make(map[string]string)}
	for _, rel := range folders {
		dir := filepath.Join(root, filepath.FromSlash(rel))
		entries, err := os.ReadDir(dir)
		if err != nil {
			t.Fatal(err)
		}
		args := language.GenerateArgs{Config: cfg, Dir: dir, Rel: rel, File: common.BuildFile(cfg, rel)}
		for _, entry := range entries {
			if !entry.IsDir() && !common.Excluded(cfg, path.Join(rel, entry.Name())) {
				args.RegularFiles = append(args.RegularFiles, entry.Name())
			}
		}
		lang := NewLanguage()
		var result language.GenerateResult
		if args.File == nil || !slices.ContainsFunc(args.File.Directives, func(d rule.Directive) bool { return d.Key == "ignore" }) {
			result = lang.GenerateRules(args)
		}
		tree.refusals = append(tree.refusals, fixture.Refusals(t, lang)...)
		if len(result.Gen) > 0 {
			common.MarkPackage(cfg, rel)
		}
		for i, r := range result.Gen {
			if names := common.MustAs[common.ImportSet](result.Imports[i]).Names; len(names) > 0 {
				tree.imports[rel+":"+r.Name()] = strings.Join(names, " ")
			}
		}
		file := args.File
		if file == nil {
			file = rule.EmptyFile(filepath.Join(dir, "BUILD.bazel"), rel)
		}
		merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
		text := string(file.Format())
		written, err := rule.LoadData("BUILD.bazel", rel, []byte(text))
		if err != nil {
			t.Fatal(err)
		}
		for _, r := range written.Rules {
			label := rel + ":" + r.Name()
			tree.rules[label] = r.Kind()
			for _, attr := range []string{"main", "srcs", "extra_srcs"} {
				if values := append(r.AttrStrings(attr), r.AttrString(attr)); values[0] != "" {
					tree.rules[label+" "+attr] = strings.Trim(strings.Join(values, " "), " ")
				}
			}
		}
		if args.File != nil || len(file.Rules) > 0 {
			tree.builds[rel] = text
		}
	}
	for rel, build := range tree.builds {
		name := "BUILD.bazel"
		if old := common.BuildFile(cfg, rel); old != nil {
			name = filepath.Base(old.Path)
		}
		fixture.Write(t, filepath.Join(root, filepath.FromSlash(rel)), name, build)
	}
	for _, notice := range common.TakeMissingMains() {
		tree.notices = append(tree.notices, notice.Message)
	}
	slices.Sort(tree.refusals)
	tree.refusals = slices.Compact(tree.refusals)
	return tree
}

func foldersOf(files map[string]string) []string {
	folders := make(map[string]bool)
	for file := range files {
		for dir := range common.Parents(file) {
			folders[dir] = true
		}
	}
	return slices.SortedFunc(maps.Keys(folders), func(a, b string) int {
		depth := func(dir string) int { return len(strings.Split(path.Join("x", dir), "/")) }
		if d := depth(b) - depth(a); d != 0 {
			return d
		}
		return strings.Compare(a, b)
	})
}

const mainSource = "pub fn main() void {}\n"

func TestModuleSpansFolders(t *testing.T) {
	for _, tc := range []struct {
		name                 string
		files, want, imports map[string]string
	}{
		{
			"library",
			map[string]string{
				"build.zig":           "",
				"clap.zig":            "const a = @import(\"clap/args.zig\");\n",
				"clap/args.zig":       "const s = @import(\"streaming.zig\");\n",
				"clap/streaming.zig":  "const clap = @import(\"../clap.zig\");\nconst dep = @import(\"dep\");\n",
				"clap/unused.zig":     "",
				"clap/README.md":      "",
				"example/simple.zig":  "const clap = @import(\"clap\");\n" + mainSource,
				"example/command.zig": "const clap = @import(\"clap\");\n" + mainSource,
			},
			map[string]string{
				":build_script":        LibraryKind,
				":build_script main":   "build.zig",
				":demo":                LibraryKind,
				":demo main":           "clap.zig",
				":demo srcs":           "clap/args.zig clap/streaming.zig clap/unused.zig",
				"example:command":      BinaryKind,
				"example:command main": "command.zig",
				"example:simple":       BinaryKind,
				"example:simple main":  "simple.zig",
			},
			map[string]string{":demo": "dep", "example:command": "clap", "example:simple": "clap"},
		},
		{
			"through other folders",
			map[string]string{
				"lib/root.zig":       "const a = @import(\"a/a.zig\");\n",
				"lib/a/a.zig":        "const b = @import(\"../b/deep/b.zig\");\n",
				"lib/b/deep/b.zig":   "const text = @embedFile(\"b.txt\");\nconst data = @import(\"../../a/a.zon\");\n",
				"lib/b/deep/b.txt":   "",
				"lib/a/a.zon":        ".{}\n",
				"lib/unrelated/x.md": "",
			},
			map[string]string{
				"lib:lib":            LibraryKind,
				"lib:lib main":       "root.zig",
				"lib:lib srcs":       "a/a.zig b/deep/b.zig",
				"lib:lib extra_srcs": "a/a.zon b/deep/b.txt",
			},
			map[string]string{},
		},
		{
			"binary",
			map[string]string{
				"app/tool.zig":      "const run = @import(\"cmd/run.zig\");\n" + mainSource,
				"app/cmd/run.zig":   "const dep = @import(\"dep\");\nconst usage = @embedFile(\"usage.txt\");\n",
				"app/cmd/usage.txt": "",
			},
			map[string]string{
				"app:tool":            BinaryKind,
				"app:tool main":       "tool.zig",
				"app:tool srcs":       "cmd/run.zig",
				"app:tool extra_srcs": "cmd/usage.txt",
			},
			map[string]string{"app:tool": "dep"},
		},
		{
			"package below",
			map[string]string{
				"lib/lib.zig":      "",
				"lib/sub/BUILD":    "",
				"lib/sub/root.zig": "const x = @import(\"x/x.zig\");\n",
				"lib/sub/x/x.zig":  "",
			},
			map[string]string{
				"lib:lib":          LibraryKind,
				"lib:lib main":     "lib.zig",
				"lib/sub:sub":      LibraryKind,
				"lib/sub:sub main": "root.zig",
				"lib/sub:sub srcs": "x/x.zig",
			},
			map[string]string{},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			tree := generateTwice(t, root, foldersOf(tc.files)...)
			if len(tree.refusals) > 0 || !maps.Equal(tree.rules, tc.want) || !maps.Equal(tree.imports, tc.imports) {
				t.Errorf("generated %q with imports %q and refusals %q, want %q with imports %q", tree.rules, tree.imports, tree.refusals, tc.want, tc.imports)
			}
		})
	}
}

func TestModuleCannotSpanFolders(t *testing.T) {
	const root = "const a = @import(\"sub/a.zig\");\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  string
	}{
		{"nothing imports the files", map[string]string{"lib/root.zig": "", "lib/sub/a.zig": "", "lib/sub/b.zig": ""}, "no module root among a.zig, b.zig"},
		{"only a test imports them", map[string]string{"lib/root.zig": "", "lib/root_test.zig": root, "lib/sub/a.zig": "", "lib/sub/b.zig": ""}, "no module root among a.zig, b.zig"},
		{"a main beside them", map[string]string{"lib/root.zig": root, "lib/sub/a.zig": "", "lib/sub/tool.zig": mainSource}, "root.zig imports \"sub/a.zig\", but sub/tool.zig needs its own rule"},
		{"a test beside them", map[string]string{"lib/root.zig": root, "lib/sub/a.zig": "", "lib/sub/a_test.zig": ""}, "root.zig imports \"sub/a.zig\", but sub/a_test.zig needs its own rule"},
		{"a BUILD file beside them", map[string]string{"lib/root.zig": root, "lib/sub/a.zig": "", "lib/sub/BUILD.bazel": ""}, "root.zig imports \"sub/a.zig\", but //lib/sub is a package of its own"},
		{"a BUILD file between", map[string]string{"lib/root.zig": "const a = @import(\"sub/deep/a.zig\");\n", "lib/sub/deep/a.zig": "", "lib/sub/BUILD.bazel": ""}, "root.zig imports \"sub/deep/a.zig\", but //lib/sub/deep is a package of its own"},
		{"a missing file in a joined folder", map[string]string{"lib/root.zig": root, "lib/sub/a.zig": "const b = @import(\"b.zig\");\n"}, "sub/a.zig reads \"b.zig\", which is missing"},
		{"a missing folder", map[string]string{"lib/root.zig": root}, "root.zig reads \"sub/a.zig\" outside this directory"},
		{"a file above the module", map[string]string{"lib/root.zig": root, "lib/sub/a.zig": "const up = @import(\"../../up.zig\");\n"}, "sub/a.zig reads \"../../up.zig\" outside this directory"},
		{"an absolute path", map[string]string{"lib/root.zig": root + "const b = @embedFile(\"/sub/b.txt\");\n", "lib/sub/a.zig": "", "lib/sub/b.txt": ""}, "root.zig reads \"/sub/b.txt\" outside this directory"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			fixture.WriteAll(t, dir, tc.files)
			fixture.WantMessages(t, generateTwice(t, dir, foldersOf(tc.files)...).refusals, []string{tc.want})
		})
	}
}

func TestModuleWithAnUnreadableSource(t *testing.T) {
	files := map[string]string{
		"lib/root.zig":    "const a = @import(\"sub/a.zig\");\nconst c = @import(\"other/c.zig\");\n",
		"lib/sub/a.zig":   "",
		"lib/sub/b.zig":   "",
		"lib/other/c.zig": "const c = 1;\n",
	}
	for _, tc := range []struct{ name, unreadable, folder, want string }{
		{"parent", "lib/root.zig", "lib/sub", "zig: lib: read root.zig: "},
		{"sibling folder", "lib/other/c.zig", "lib", "zig: lib: read other/c.zig: "},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, files)
			fixture.MakeUnreadable(t, filepath.Join(root, filepath.FromSlash(tc.unreadable)))
			tree := generateTwice(t, root, tc.folder)
			fixture.WantMessages(t, tree.refusals, []string{tc.want})
			if len(tree.rules) > 0 {
				t.Errorf("generated %q, want nothing", tree.rules)
			}
		})
	}
}

func rerunTwice(t *testing.T, build string, steps ...fixture.Step) {
	t.Helper()
	for i := range steps {
		first := fixture.Rerun(t, NewLanguage, build, steps[:i+1]...)
		second := fixture.Rerun(t, NewLanguage, build, append(slices.Clone(steps[:i+1]), fixture.Step{Want: steps[i].Want})...)
		if once, twice := string(first.Format()), string(second.Format()); once != twice {
			t.Errorf("step %d: a second run changed\n%s\nto\n%s", i, once, twice)
		}
	}
}

func TestModuleSpanningFoldersRerun(t *testing.T) {
	const importsArgs = "const a = @import(\"sub/args.zig\");\n"
	rerunTwice(t, "",
		fixture.Step{Write: map[string]string{"demo.zig": importsArgs, "sub/args.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": `["sub/args.zig"]`}},
		fixture.Step{Write: map[string]string{"sub/args.zig": "const n = @import(\"new/n.zig\");\nconst t = @embedFile(\"t.txt\");\n", "sub/new/n.zig": "", "sub/t.txt": ""}, Want: map[string]string{"demo.srcs": `["sub/args.zig","sub/new/n.zig"]`, "demo.extra_srcs": `["sub/t.txt"]`}},
		fixture.Step{Write: map[string]string{"sub/args.zig": ""}, Remove: []string{"sub/new/n.zig", "sub/t.txt"}, Want: map[string]string{"demo.srcs": `["sub/args.zig"]`, "demo.extra_srcs": ""}},
		fixture.Step{Write: map[string]string{"demo.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": ""}},
	)
	rerunTwice(t, "",
		fixture.Step{Write: map[string]string{"cli.zig": importsArgs + mainSource, "sub/args.zig": ""}, Want: map[string]string{"cli.srcs": `["sub/args.zig"]`, "demo": ""}},
	)
}

func TestModuleKeepsHandWrittenExtraSrcs(t *testing.T) {
	const written = "zig_library(\n    name = \"demo\",\n    extra_srcs = [\"//pkg/demo/sub:a.zig\"],  # keep\n    main = \"demo.zig\",\n)\n"
	rerunTwice(t, written,
		fixture.Step{Write: map[string]string{"demo.zig": "const a = @import(\"sub/a.zig\");\n", "sub/a.zig": "", "sub/BUILD.bazel": ""}, Want: map[string]string{"demo.extra_srcs": `["//pkg/demo/sub:a.zig"]`}},
	)
}

func TestModuleChangesInOneRun(t *testing.T) {
	const (
		imports  = "const a = @import(\"sub/args.zig\");\n"
		demo     = "zig_library(\n    name = \"demo\",\n    srcs = [\"sub/args.zig\"],\n    main = \"demo.zig\",\n    visibility = [\"//visibility:public\"],\n)\n"
		tool     = "zig_binary(\n    name = \"tool\",\n    srcs = [\"sub/args.zig\"],\n    main = \"tool.zig\",\n)\n"
		mine     = "zig_library(\n    name = \"mine\",\n    srcs = [\"sub/args.zig\"],\n    main = \"demo.zig\",\n)\n"
		rooted   = "zig_library(\n    name = \"demo\",\n    main = \"tool.zig\",\n    visibility = [\"//visibility:public\"],\n)\n"
		program  = "zig_binary(\n    name = \"demo_bin\",\n    main = \"demo.zig\",\n    deps = [\":demo\"],\n)\n"
		embedded = "zig_library(\n    name = \"demo\",\n    srcs = [\"sub/args.zig\"],\n    extra_srcs = [\"sub/t.txt\"],\n    main = \"demo.zig\",\n    visibility = [\"//visibility:public\"],\n)\n"
	)
	flat := strings.ReplaceAll(demo, "sub/", "")
	edited := strings.Replace(demo, "    main", "    import_name = \"d\",\n    main", 1)
	withDeps := strings.Replace(demo, "    main", "    deps = [\"//x:y\"],\n    main", 1)
	lone := strings.Replace(withDeps, "    srcs = [\"sub/args.zig\"],\n", "", 1)
	const (
		goneNotice = "zig_library \"demo\" in BUILD.bazel is broken: main file demo.zig does not exist; fix or delete the target"
		keptNotice = "zig_library \"demo\" in BUILD.bazel stays: main file demo.zig is now a program, and dx did not write the target as it is; delete the target if nothing needs it"
	)
	type files = map[string]string
	own := files{"sub:sub": LibraryKind, "sub:sub main": "args.zig"}
	with := func(more files) files {
		all := maps.Clone(own)
		maps.Copy(all, more)
		return all
	}
	mineStays := files{":mine": LibraryKind, ":mine main": "demo.zig", ":mine srcs": "sub/args.zig"}
	for _, tc := range []struct {
		name             string
		files, want      files
		refusals, notice []string
	}{
		{
			name: "library stops importing", files: files{"BUILD.bazel": demo, "demo.zig": "", "sub/args.zig": ""},
			want: with(files{":demo": LibraryKind, ":demo main": "demo.zig"}),
		},
		{
			name: "library stops importing two files", files: files{"BUILD.bazel": demo, "demo.zig": "", "sub/args.zig": "", "sub/b.zig": ""},
			refusals: []string{"no module root among args.zig, b.zig"},
		},
		{
			name: "library stops importing a file that embeds another", files: files{"BUILD.bazel": embedded, "demo.zig": "", "sub/args.zig": "const t = @embedFile(\"t.txt\");\n", "sub/t.txt": ""},
			want: with(files{":demo": LibraryKind, ":demo main": "demo.zig", "sub:sub extra_srcs": "t.txt"}),
		},
		{
			name: "binary stops importing", files: files{"BUILD.bazel": tool, "tool.zig": mainSource, "sub/args.zig": ""},
			want: with(files{":tool": BinaryKind, ":tool main": "tool.zig"}),
		},
		{
			name: "a source of a binary becomes a main", files: files{"BUILD.bazel": strings.ReplaceAll(tool, "sub/", ""), "tool.zig": mainSource, "args.zig": mainSource},
			want: files{":tool": BinaryKind, ":tool main": "tool.zig", ":args": BinaryKind, ":args main": "args.zig"},
		},
		{
			name: "a source of a deleted binary becomes a main", files: files{"BUILD.bazel": strings.ReplaceAll(tool, "sub/", ""), "args.zig": mainSource},
			want: files{":args": BinaryKind, ":args main": "args.zig"},
		},
		{
			name: "a kept entry holds the folder", files: files{"BUILD.bazel": strings.Replace(demo, "\"sub/args.zig\"", "\n        \"sub/args.zig\",  # keep\n    ", 1), "demo.zig": "", "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "a file between the folders", files: files{"BUILD.bazel": demo, "demo.zig": "const n = @import(\"sub/new/n.zig\");\n", "sub/args.zig": "", "sub/new/n.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig sub/new/n.zig"},
		},
		{
			name: "a main between the folders", files: files{"demo.zig": "const n = @import(\"sub/new/n.zig\");\n", "sub/tool.zig": mainSource, "sub/new/n.zig": ""},
			refusals: []string{"demo.zig imports \"sub/new/n.zig\", but sub/tool.zig needs its own rule"},
		},
		{
			name: "a library written by hand", files: files{"BUILD.bazel": mine, "demo.zig": imports, "sub/args.zig": "", "sub/b.zig": ""},
			want: mineStays,
		},
		{
			name: "a binary written by hand", files: files{"BUILD.bazel": strings.Replace(tool, "\"tool\"", "\"mine\"", 1), "tool.zig": imports + mainSource, "sub/args.zig": "", "sub/b.zig": ""},
			want: files{":mine": BinaryKind, ":mine main": "tool.zig", ":mine srcs": "sub/args.zig"},
		},
		{
			name: "a binary takes the whole folder", files: files{"BUILD.bazel": tool, "tool.zig": imports + mainSource, "sub/args.zig": "", "sub/b.zig": ""},
			want: files{":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "sub/args.zig sub/b.zig"},
		},
		{
			name: "a binary keeps the files of another binary apart", files: files{"BUILD.bazel": "zig_binary(\n    name = \"mine\",\n    srcs = [\"sub/b.zig\"],\n    main = \"other.zig\",\n)\n", "other.zig": mainSource, "tool.zig": imports + mainSource, "sub/args.zig": "", "sub/b.zig": ""},
			want: files{":mine": BinaryKind, ":mine main": "other.zig", ":mine srcs": "sub/b.zig", ":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "sub/args.zig"},
		},
		{
			name: "a test written by hand beside a library written by hand", files: files{"BUILD.bazel": mine + "\nzig_test(\n    name = \"t\",\n    main = \"sub/args_test.zig\",\n)\n", "demo.zig": imports, "sub/args.zig": "", "sub/args_test.zig": ""},
			want: files{":mine": LibraryKind, ":mine main": "demo.zig", ":mine srcs": "sub/args.zig", ":t": TestKind, ":t main": "sub/args_test.zig"},
		},
		{
			name: "a test written by hand beside a generated library", files: files{"BUILD.bazel": demo + "\nzig_test(\n    name = \"t\",\n    main = \"sub/args_test.zig\",\n)\n", "demo.zig": imports, "sub/args.zig": "", "sub/args_test.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":t": TestKind, ":t main": "sub/args_test.zig"},
		},
		{
			name: "the library root is excluded", files: files{"BUILD.bazel": "# gazelle:exclude demo.zig\n\n" + demo, "demo.zig": imports, "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "an excluded library root becomes a main", files: files{"BUILD.bazel": "# gazelle:exclude demo.zig\n\n" + demo, "demo.zig": mainSource, "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "the run ignores the module", files: files{"BUILD.bazel": "# gazelle:ignore\n\n" + demo, "demo.zig": "", "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "the library root becomes a main and stops importing", files: files{"BUILD.bazel": demo, "demo.zig": mainSource, "sub/args.zig": ""},
			want: with(files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig"}),
		},
		{
			name: "the library root becomes a main and keeps importing", files: files{"BUILD.bazel": demo, "demo.zig": imports + mainSource, "sub/args.zig": ""},
			want: files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig"},
		},
		{
			name: "the root of an edited library becomes a main and stops importing", files: files{"BUILD.bazel": edited, "demo.zig": mainSource, "sub/args.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the root of an edited library becomes a main and keeps importing", files: files{"BUILD.bazel": edited, "demo.zig": imports + mainSource, "sub/args.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the library root of one folder becomes a main and stops importing", files: files{"BUILD.bazel": flat, "demo.zig": mainSource},
			want: files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig"},
		},
		{
			name: "the library root of one folder becomes a main and keeps importing", files: files{"BUILD.bazel": flat, "demo.zig": strings.ReplaceAll(imports, "sub/", "") + mainSource, "args.zig": ""},
			want: files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "args.zig"},
		},
		{
			name: "the module is refused after its library root is deleted", files: files{"BUILD.bazel": demo, "a.zig": "", "b.zig": "", "sub/args.zig": ""},
			want:     files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
			refusals: []string{"no module root among a.zig, b.zig"},
		},
		{name: "the library root is deleted", files: files{"BUILD.bazel": demo, "sub/args.zig": ""}, want: own},
		{name: "the binary root is deleted", files: files{"BUILD.bazel": tool, "sub/args.zig": ""}, want: own},
		{
			name: "the library root is deleted and a binary imports the folder", files: files{"BUILD.bazel": demo, "tool.zig": imports + mainSource, "sub/args.zig": ""},
			want: files{":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "sub/args.zig"},
		},
		{
			name: "the library root is replaced", files: files{"BUILD.bazel": demo, "other.zig": imports, "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "other.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "the root of an edited library is deleted", files: files{"BUILD.bazel": edited, "sub/args.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
			notice: []string{goneNotice},
		},
		{
			name: "the root of a library with deps becomes a main", files: files{"BUILD.bazel": withDeps, "demo.zig": imports + mainSource, "sub/args.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the root of a library marked keep becomes a main", files: files{"BUILD.bazel": "# keep\n" + demo, "demo.zig": imports + mainSource, "sub/args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
		},
		{
			name: "the root of a library with deps and no other source becomes a main", files: files{"BUILD.bazel": lone, "demo.zig": mainSource},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the root of a library that leaves out a file becomes a main", files: files{"BUILD.bazel": demo, "demo.zig": imports + mainSource, "sub/args.zig": "", "sub/b.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig sub/b.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the root of a library with another data file becomes a main", files: files{"BUILD.bazel": embedded, "demo.zig": imports + mainSource, "sub/args.zig": "", "sub/t.txt": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig", ":demo extra_srcs": "sub/t.txt", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig"},
			notice: []string{keptNotice},
		},
		{
			name: "the root of a library with data files becomes a main", files: files{"BUILD.bazel": embedded, "demo.zig": imports + mainSource, "sub/args.zig": "const t = @embedFile(\"t.txt\");\n", "sub/t.txt": ""},
			want: files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "sub/args.zig", ":demo_bin extra_srcs": "sub/t.txt"},
		},
		{
			name: "the root of a library with deps is deleted", files: files{"BUILD.bazel": withDeps, "sub/args.zig": ""},
			want:   files{":demo": LibraryKind, ":demo main": "demo.zig", ":demo srcs": "sub/args.zig"},
			notice: []string{goneNotice},
		},
		{
			name: "the root of a binary with deps is deleted", files: files{"BUILD.bazel": strings.Replace(tool, "    main", "    deps = [\"//x:y\"],\n    main", 1), "sub/args.zig": ""},
			want: files{":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "sub/args.zig"},
		},
		{
			name: "a new main leaves one file out", files: files{"BUILD.bazel": strings.Replace(flat, "\"args.zig\"", "\"args.zig\", \"util.zig\"", 1), "demo.zig": strings.ReplaceAll(imports, "sub/", "") + mainSource, "args.zig": "", "util.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "util.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "args.zig"},
		},
		{
			name: "a main leaves one file out of a new package", files: files{"tool.zig": strings.ReplaceAll(imports, "sub/", "") + mainSource, "args.zig": "", "util.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "util.zig", ":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "args.zig"},
		},
		{
			name: "a binary of one folder stops importing", files: files{"BUILD.bazel": strings.ReplaceAll(tool, "sub/", ""), "tool.zig": mainSource, "args.zig": ""},
			want: files{":demo": LibraryKind, ":demo main": "args.zig", ":tool": BinaryKind, ":tool main": "tool.zig"},
		},
		{
			name: "the root of a library is deleted and its file joins a program",
			files: files{
				"BUILD.bazel": rooted + program,
				"demo.zig":    "const u = @import(\"util.zig\");\n" + mainSource, "util.zig": "const d = @import(\"demo.zig\");\n",
			},
			want: files{":demo_bin": BinaryKind, ":demo_bin main": "demo.zig", ":demo_bin srcs": "util.zig"},
		},
		{
			name: "a library changes its root and leaves out a file of the old one",
			files: files{
				"BUILD.bazel": strings.Replace(rooted, "tool.zig", "util.zig", 1) + program +
					"zig_binary(\n    name = \"args\",\n    srcs = [\"sub/a.zig\", \"sub/b.zig\"],\n    main = \"args.zig\",\n    deps = [\":demo\"],\n)\n" +
					"zig_binary(\n    name = \"tool\",\n    srcs = [\"args.zig\", \"sub/a.zig\", \"sub/b.zig\"],\n    main = \"tool.zig\",\n    deps = [\":demo\"],\n)\n",
				"args.zig": "const d = @import(\"demo.zig\");\nconst u = @import(\"util.zig\");\n", "demo.zig": mainSource, "util.zig": "",
				"tool.zig": "const d = @import(\"demo.zig\");\nconst a = @import(\"sub/a.zig\");\n", "sub/a.zig": "const u = @import(\"../util.zig\");\n", "sub/b.zig": "",
			},
			want: files{
				":demo": LibraryKind, ":demo main": "demo.zig", ":demo_bin": BinaryKind, ":demo_bin main": "demo.zig",
				":args": BinaryKind, ":args main": "args.zig", ":args srcs": "sub/a.zig sub/b.zig",
				":tool": BinaryKind, ":tool main": "tool.zig", ":tool srcs": "args.zig sub/a.zig sub/b.zig",
			},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			got := generateTwice(t, root, foldersOf(tc.files)...)
			fixture.WantMessages(t, got.refusals, tc.refusals)
			if (len(tc.refusals) == 0 || tc.want != nil) && !maps.Equal(got.rules, tc.want) || !slices.Equal(got.notices, tc.notice) {
				t.Errorf("rules %q, notices %q; want rules %q, notices %q", got.rules, got.notices, tc.want, tc.notice)
			}
		})
	}
}
