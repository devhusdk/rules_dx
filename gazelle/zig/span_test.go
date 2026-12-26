package zig

import (
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

type generatedTree struct {
	attrs    map[string]string
	refusals []string
}

func generateFolders(t *testing.T, root string, folders ...string) generatedTree {
	t.Helper()
	cfg := &config.Config{RepoRoot: root, RepoName: "demo", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}
	common.CacheDirs(cfg)
	tree := generatedTree{attrs: make(map[string]string)}
	for _, rel := range folders {
		dir := filepath.Join(root, filepath.FromSlash(rel))
		entries, err := os.ReadDir(dir)
		if err != nil {
			t.Fatal(err)
		}
		args := language.GenerateArgs{Config: cfg, Dir: dir, Rel: rel, File: common.BuildFile(cfg, rel)}
		for _, entry := range entries {
			if entry.IsDir() {
				args.Subdirs = append(args.Subdirs, entry.Name())
			} else {
				args.RegularFiles = append(args.RegularFiles, entry.Name())
			}
		}
		lang := NewLanguage()
		result := lang.GenerateRules(args)
		tree.refusals = append(tree.refusals, fixture.Refusals(t, lang)...)
		if len(result.Gen) > 0 {
			common.MarkPackage(cfg, rel)
		}
		for i, r := range result.Gen {
			label := rel + ":" + r.Name()
			tree.attrs[label] = r.Kind()
			for _, attr := range []string{"main", "srcs", "extra_srcs"} {
				if values := append(r.AttrStrings(attr), r.AttrString(attr)); values[0] != "" {
					tree.attrs[label+" "+attr] = strings.Trim(strings.Join(values, " "), " ")
				}
			}
			if names := common.MustAs[common.ImportSet](result.Imports[i]).Names; len(names) > 0 {
				tree.attrs[label+" imports"] = strings.Join(names, " ")
			}
		}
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
		name  string
		files map[string]string
		want  map[string]string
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
				":demo":                   LibraryKind,
				":demo main":              "clap.zig",
				":demo srcs":              "clap/args.zig clap/streaming.zig clap/unused.zig",
				":demo imports":           "dep",
				"example:command":         BinaryKind,
				"example:command main":    "command.zig",
				"example:command imports": "clap",
				"example:simple":          BinaryKind,
				"example:simple main":     "simple.zig",
				"example:simple imports":  "clap",
			},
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
				"app:tool imports":    "dep",
			},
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
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			tree := generateFolders(t, root, foldersOf(tc.files)...)
			if len(tree.refusals) > 0 || !maps.Equal(tree.attrs, tc.want) {
				t.Errorf("generated %q with refusals %q, want %q", tree.attrs, tree.refusals, tc.want)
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
			fixture.WantMessages(t, generateFolders(t, dir, foldersOf(tc.files)...).refusals, []string{tc.want})
		})
	}
}

func TestModuleWithAnUnreadableSource(t *testing.T) {
	files := map[string]string{
		"lib/root.zig":    "const a = @import(\"sub/a.zig\");\nconst c = @import(\"other/c.zig\");\n",
		"lib/sub/a.zig":   "",
		"lib/sub/b.zig":   "",
		"lib/other/c.zig": "",
	}
	for _, tc := range []struct{ name, unreadable, folder, want string }{
		{"parent", "lib/root.zig", "lib/sub", "zig: lib: read root.zig: "},
		{"sibling folder", "lib/other/c.zig", "lib", "zig: lib: read other/c.zig: "},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if os.Getuid() == 0 {
				t.Skip("root reads every file")
			}
			root := t.TempDir()
			fixture.WriteAll(t, root, files)
			if err := os.Chmod(filepath.Join(root, filepath.FromSlash(tc.unreadable)), 0); err != nil {
				t.Fatal(err)
			}
			tree := generateFolders(t, root, tc.folder)
			fixture.WantMessages(t, tree.refusals, []string{tc.want})
			if len(tree.attrs) > 0 {
				t.Errorf("generated %q, want nothing", tree.attrs)
			}
		})
	}
}

func TestModuleSpanningFoldersRerun(t *testing.T) {
	const importsArgs = "const a = @import(\"sub/args.zig\");\n"
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"demo.zig": importsArgs, "sub/args.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": `["sub/args.zig"]`}},
		fixture.Step{Write: map[string]string{"sub/args.zig": "const n = @import(\"new/n.zig\");\nconst t = @embedFile(\"t.txt\");\n", "sub/new/n.zig": "", "sub/t.txt": ""}, Want: map[string]string{"demo.srcs": `["sub/args.zig","sub/new/n.zig"]`, "demo.extra_srcs": `["sub/t.txt"]`}},
		fixture.Step{Write: map[string]string{"sub/args.zig": ""}, Remove: []string{"sub/new/n.zig", "sub/t.txt"}, Want: map[string]string{"demo.srcs": `["sub/args.zig"]`, "demo.extra_srcs": ""}},
		fixture.Step{Write: map[string]string{"demo.zig": ""}, Want: map[string]string{"demo.main": `"demo.zig"`, "demo.srcs": ""}},
	)
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{Write: map[string]string{"cli.zig": importsArgs + mainSource, "sub/args.zig": ""}, Want: map[string]string{"cli.srcs": `["sub/args.zig"]`, "demo": ""}},
	)
}

func TestModuleKeepsHandWrittenExtraSrcs(t *testing.T) {
	const written = "zig_library(\n    name = \"demo\",\n    extra_srcs = [\"//pkg/demo/sub:a.zig\"],  # keep\n    main = \"demo.zig\",\n)\n"
	fixture.Rerun(t, NewLanguage, written,
		fixture.Step{Write: map[string]string{"demo.zig": "const a = @import(\"sub/a.zig\");\n", "sub/a.zig": "", "sub/BUILD.bazel": ""}, Want: map[string]string{"demo.extra_srcs": `["//pkg/demo/sub:a.zig"]`}},
	)
}
