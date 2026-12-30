package dispatch

import (
	"bytes"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazelbuild/rules_go/go/runfiles"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func buildFiles(t *testing.T, root string) map[string]string {
	t.Helper()
	builds := map[string]string{}
	err := fs.WalkDir(os.DirFS(root), ".", func(name string, d fs.DirEntry, err error) error {
		if err != nil || d.Name() != "BUILD.bazel" {
			return err
		}
		content, err := os.ReadFile(filepath.Join(root, name))
		builds[name] = string(content)
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	return builds
}

func applied(before map[string]string, manifest common.IntendedManifest) map[string]string {
	after := maps.Clone(before)
	for _, file := range manifest.Files {
		content := file.CreateContent
		var at uint64
		for _, edit := range file.Edits {
			content = append(append(content, file.OriginalContent[at:edit.Start]...), edit.Replacement...)
			at = edit.End
		}
		after[file.Path] = string(append(content, file.OriginalContent[at:]...))
	}
	return after
}

func TestTargetsFollowTheNearestMappedMacro(t *testing.T) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE_BINARY"))
	if err != nil {
		t.Fatal(err)
	}
	type files = map[string]string
	type step struct {
		write   files
		remove  []string
		want    files
		notices []string
		failure string
	}
	const (
		app     = "p/c/BUILD.bazel"
		deep    = "p/c/deep/BUILD.bazel"
		wrapper = "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ndef %s(**kwargs):\n    cc_library(**kwargs)\n"
	)
	macro := func(name string) string { return strings.ReplaceAll(wrapper, "%s", name) }
	mapKind := func(kind, name, file string) string {
		return "# gazelle:map_kind " + kind + " " + name + " " + file + "\n\n"
	}
	target := func(file, name string) string {
		return "load(\"" + file + "\", \"" + name + "\")\n\n" + name + "(\n    name = \"own\",\n    srcs = [\"a.cc\"],\n    copts = [\"-Wall\"],\n    tags = [\"mine\"],\n    visibility = [\"//visibility:public\"],\n    deps = [\"//q\"],\n)\n"
	}
	base := files{
		"MODULE.bazel":  "",
		"BUILD.bazel":   "# gazelle:lang dx_dispatch,cc\n",
		"p/BUILD.bazel": mapKind("cc_library", "lax", "//p:defs.bzl"),
		"p/defs.bzl":    macro("lax"),
		"p/c/a.cc":      "#include \"q/q.h\"\n",
		"q/q.h":         "",
	}
	for _, tc := range []struct {
		name  string
		steps []step
	}{
		{
			name: "a macro of the same name from another file, added and removed",
			steps: []step{
				{write: files{app: target("//p:defs.bzl", "lax")}, want: files{app: target("//p:defs.bzl", "lax")}},
				{
					write: files{"p/c/defs.bzl": macro("lax"), app: mapKind("cc_library", "lax", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "lax", "//p/c:defs.bzl") + target("//p/c:defs.bzl", "lax")},
				},
				{
					write:   files{app: target("//p/c:defs.bzl", "lax")},
					want:    files{app: target("//p/c:defs.bzl", "lax")},
					notices: []string{"//p/c:own: lax from //p/c:defs.bzl stays, but # gazelle:map_kind gives this folder lax from //p:defs.bzl; to use that, change the target and its load"},
				},
				{remove: []string{"p/c/defs.bzl"}, want: files{app: target("//p:defs.bzl", "lax")}},
			},
		},
		{
			name: "a macro of another name, added and removed with its file",
			steps: []step{
				{
					write: files{"p/c/defs.bzl": macro("laxer"), app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer")},
				},
				{write: files{app: target("//p/c:defs.bzl", "laxer")}, want: files{app: target("//p/c:defs.bzl", "laxer")}},
				{
					remove:  []string{"p/c/defs.bzl"},
					want:    files{app: target("//p/c:defs.bzl", "laxer")},
					notices: []string{"p/c/BUILD.bazel loads laxer from //p/c:defs.bzl, but p/c/defs.bzl does not exist; create it, or correct the label"},
				},
				{
					write: files{app: strings.ReplaceAll(target("", "cc_library"), "load(\"\", \"cc_library\")\n\n", "")},
					want:  files{app: target("//p:defs.bzl", "lax")},
				},
			},
		},
		{
			name: "targets in a folder below the nested mapping",
			steps: []step{{
				write: files{
					"p/c/defs.bzl": macro("laxer"), "p/c/deep/a.cc": "#include \"q/q.h\"\n",
					app:  mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer"),
					deep: target("//p:defs.bzl", "lax"),
				},
				want: files{deep: target("//p/c:defs.bzl", "laxer")},
			}},
		},
		{
			name: "a nested mapping back to the plain rule",
			steps: []step{{
				write: files{app: mapKind("cc_library", "cc_library", "@rules_dx//cc:defs.bzl") + target("//p:defs.bzl", "lax")},
				want:  files{app: mapKind("cc_library", "cc_library", "@rules_dx//cc:defs.bzl") + target("@rules_dx//cc:defs.bzl", "cc_library")},
			}},
		},
		{
			name: "a load keeps the symbols and the first argument follows",
			steps: []step{{
				write: files{
					"p/c/defs.bzl": macro("laxer"),
					app:            mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "load(\"//p:defs.bzl\", \"OPTIONS\", \"lax\", \"maybe\")\n\nmaybe(\n    lax,\n    name = \"own\",\n    srcs = [\"a.cc\"],\n    copts = OPTIONS,\n)\n",
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "load(\"//p:defs.bzl\", \"OPTIONS\", \"maybe\")\nload(\"//p/c:defs.bzl\", \"laxer\")\n\nmaybe(\n    laxer,\n    name = \"own\",\n    srcs = [\"a.cc\"],\n    copts = OPTIONS,\n)\n"},
			}},
		},
		{
			name: "a macro that no mapping names",
			steps: []step{{
				write: files{
					"p/c/defs.bzl": macro("laxer"), "tools/defs.bzl": macro("mine"), "tools/BUILD.bazel": "",
					app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//tools:defs.bzl", "mine"),
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//tools:defs.bzl", "mine")},
			}},
		},
		{
			name: "a load of a missing file that cannot be repaired",
			steps: []step{
				{
					write:   files{app: strings.Replace(strings.Replace(target("//p/c:gone.bzl", "lax"), "\"lax\"", "\"OPTS\", \"lax\"", 1), "[\"-Wall\"]", "OPTS", 1)},
					want:    files{app: strings.Replace(strings.Replace(target("//p:defs.bzl", "lax"), "\n", "\nload(\"//p/c:gone.bzl\", \"OPTS\")\n", 1), "[\"-Wall\"]", "OPTS", 1)},
					notices: []string{"p/c/BUILD.bazel loads OPTS from //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write:   files{app: strings.Replace(target("//p/c:gone.bzl", "mine"), "\"mine\"", "mine = \"lax\"", 1)},
					want:    files{app: strings.Replace(target("//p/c:gone.bzl", "mine"), "\"mine\"", "mine = \"lax\"", 1)},
					notices: []string{"p/c/BUILD.bazel loads mine from //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write:   files{app: target("//p/c:gone.bzl", "mine")},
					want:    files{app: target("//p/c:gone.bzl", "mine")},
					notices: []string{"p/c/BUILD.bazel loads mine from //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write: files{"p/fixture/BUILD.bazel": "load(\"//p:gone.bzl\", \"fixture\")\n\nfixture(name = \"broken\")\n", app: strings.ReplaceAll(target("", "cc_library"), "load(\"\", \"cc_library\")\n\n", "")},
					want: files{
						"p/fixture/BUILD.bazel": "load(\"//p:gone.bzl\", \"fixture\")\n\nfixture(name = \"broken\")\n",
						app:                     target("//p:defs.bzl", "lax"),
					},
					notices: []string{"p/fixture/BUILD.bazel loads fixture from //p:gone.bzl, but p/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					remove: []string{"p/fixture/BUILD.bazel"},
				},
				{write: files{app: target("@other//p:gone.bzl", "mine")}},
			},
		},
		{
			name: "a mapping that names a missing file",
			steps: []step{
				{
					write:   files{app: mapKind("cc_library", "laxer", "//p/c:gone.bzl") + target("//p:defs.bzl", "lax")},
					failure: "# gazelle:map_kind cc_library laxer //p/c:gone.bzl applies to //p/c, but p/c/gone.bzl does not exist; create it, or correct the label",
				},
				{
					write:   files{app: mapKind("cc_library", "laxer", "//p/c:gone.bzl")},
					failure: "# gazelle:map_kind cc_library laxer //p/c:gone.bzl applies to //p/c, but p/c/gone.bzl does not exist; create it, or correct the label",
				},
				{
					write:   files{app: mapKind("cc_library", "laxer", "//p/c:gone.bzl") + target("//p/c:gone.bzl", "laxer")},
					want:    files{app: mapKind("cc_library", "laxer", "//p/c:gone.bzl") + target("//p/c:gone.bzl", "laxer")},
					notices: []string{"p/c/BUILD.bazel loads laxer from //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write: files{app: mapKind("cc_library", "laxer", "@other//p:gone.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "laxer", "@other//p:gone.bzl") + target("@other//p:gone.bzl", "laxer")},
				},
			},
		},
		{
			name: "a target whose source and macro file are gone",
			steps: []step{
				{write: files{"p/c/defs.bzl": macro("laxer"), app: mapKind("cc_library", "laxer", "//p/c:defs.bzl")}},
				{
					remove: []string{"p/c/defs.bzl", "p/c/a.cc"},
					want:   files{app: "# gazelle:map_kind cc_library laxer //p/c:defs.bzl\n"},
				},
			},
		},
		{
			name: "a handwritten load beside a mapping that names a missing file",
			steps: []step{
				{
					write: files{
						"p/BUILD.bazel": mapKind("cc_library", "lax", ":defs.bzl"),
						app:             "load(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n",
					},
					remove: []string{"p/c/a.cc"},
					want:   files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n"},
				},
				{
					write: files{app: "load(\"@other//:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n"},
					want:  files{app: "load(\"@other//:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n"},
				},
			},
		},
		{
			name: "a mapping whose file no package holds",
			steps: []step{
				{
					write:   files{"tools/defs.bzl": macro("laxer"), app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//p:defs.bzl", "lax")},
					failure: "# gazelle:map_kind cc_library laxer //tools:defs.bzl applies to //p/c, but tools has no BUILD file, so Bazel cannot load tools/defs.bzl; create one, or correct the label",
				},
				{
					write: files{app: mapKind("cc_library", "laxer", "//:tools/defs.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "laxer", "//:tools/defs.bzl") + target("//:tools/defs.bzl", "laxer")},
				},
				{
					write: files{"tools/BUILD": "", "BUILD.bazel": "# gazelle:lang dx_dispatch,cc\n# gazelle:build_file_name BUILD.bazel\n", app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//tools:defs.bzl", "laxer")},
				},
				{
					write:  files{"tools/tool.cc": "#include \"q/q.h\"\n", app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//p:defs.bzl", "lax")},
					remove: []string{"tools/BUILD"},
					want:   files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//tools:defs.bzl", "laxer")},
				},
			},
		},
		{
			name: "a vendored workspace that Bazel reads from the main root",
			steps: []step{
				{
					write: files{
						"third_party/BUILD.bazel": mapKind("cc_library", "laxer", "//tools:defs.bzl"),
						"tools/defs.bzl":          macro("laxer"), "tools/BUILD.bazel": "",
						"third_party/foo/REPO.bazel": "", "third_party/foo/f.cc": "#include \"q/q.h\"\n",
						"third_party/foo/BUILD.bazel": strings.ReplaceAll(target("//tools:defs.bzl", "laxer"), "a.cc", "f.cc"),
					},
					want: files{"third_party/foo/BUILD.bazel": strings.ReplaceAll(target("//tools:defs.bzl", "laxer"), "a.cc", "f.cc")},
				},
				{write: files{"third_party/foo/tools/defs.bzl": macro("laxer")}},
				{
					write:   files{"third_party/foo/BUILD.bazel": ""},
					remove:  []string{"tools/defs.bzl", "third_party/foo/tools/defs.bzl"},
					failure: "# gazelle:map_kind cc_library laxer //tools:defs.bzl applies to //third_party/foo, but third_party/foo/tools/defs.bzl does not exist; create it, or correct the label",
				},
			},
		},
		{
			name: "labels of a nested workspace start at its root",
			steps: []step{
				{
					write: files{
						"p/c/MODULE.bazel": "", "p/c/tools/BUILD.bazel": "", "p/c/tools/defs.bzl": macro("laxer") + macro("mine"),
						app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//p:defs.bzl", "lax"),
					},
					want: files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//tools:defs.bzl", "laxer")},
				},
				{
					write: files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//tools:defs.bzl", "mine")},
					want:  files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//tools:defs.bzl", "mine")},
				},
				{
					write:   files{app: mapKind("cc_library", "laxer", "//tools:defs.bzl") + target("//p:defs.bzl", "lax")},
					remove:  []string{"p/c/tools/defs.bzl"},
					failure: "# gazelle:map_kind cc_library laxer //tools:defs.bzl applies to //p/c, but p/c/tools/defs.bzl does not exist; create it, or correct the label",
				},
			},
		},
		{
			name: "comments of a replaced load",
			steps: []step{{
				write: files{
					"p/c/defs.bzl": macro("laxer"),
					app:            mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "# Why we wrap.\n" + strings.Replace(target("//p:defs.bzl", "lax"), "\"lax\")", "\"lax\")  # beside", 1),
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "# Why we wrap.\n\n" + strings.Replace(target("//p/c:defs.bzl", "laxer"), "\"laxer\")", "\"laxer\")  # beside", 1)},
			}, {
				write: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "load(\"//p:defs.bzl\", \"lax\")", "load(\n    \"//p:defs.bzl\",\n    # inside\n    \"lax\",\n)", 1)},
				want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p/c:defs.bzl", "laxer"), "load(\"//p/c:defs.bzl\", \"laxer\")", "load(\n    \"//p/c:defs.bzl\",\n    # inside\n    \"laxer\",\n)", 1)},
			}},
		},
		{
			name: "one macro for two rules that a folder splits",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": "# gazelle:map_kind cc_binary lax //p:defs.bzl\n" + mapKind("cc_library", "lax", "//p:defs.bzl"),
					"p/c/defs.bzl":  macro("laxer") + macro("program"),
					app:             "# gazelle:map_kind cc_binary program //p/c:defs.bzl\n" + mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax"),
				},
				want:    files{app: "# gazelle:map_kind cc_binary program //p/c:defs.bzl\n" + mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax")},
				notices: []string{"//p/c:own: lax from //p:defs.bzl stays, but # gazelle:map_kind gives this folder program from //p/c:defs.bzl or laxer from //p/c:defs.bzl; to use that, change the target and its load"},
			}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			treetest.Write(t, root, base)
			run := func() common.IntendedManifest {
				out := filepath.Join(t.TempDir(), "intended.json")
				cmd := exec.CommandContext(t.Context(), gazelle, "update", "-repo_root="+root)
				cmd.Dir = root
				cmd.Env = append(os.Environ(), common.EnvIntendedManifest+"="+out, common.EnvGenerateMode+"=default", common.EnvGenerateScope+`=[{"element":"//...","dirs":[""],"recursive":true}]`)
				output, runErr := cmd.CombinedOutput()
				if runErr != nil && !bytes.Contains(output, []byte("Generation failed")) {
					t.Fatalf("%v\n%s", runErr, output)
				}
				return readManifest(t, out)
			}
			for i, step := range tc.steps {
				treetest.Write(t, root, step.write)
				for _, name := range step.remove {
					if removeErr := os.Remove(filepath.Join(root, name)); removeErr != nil {
						t.Fatal(removeErr)
					}
				}
				before := buildFiles(t, root)
				manifest := run()
				after := buildFiles(t, root)
				if step.failure != "" {
					if len(manifest.Errors) != 1 || !strings.Contains(manifest.Errors[0].Message, step.failure) || !maps.Equal(before, after) {
						t.Fatalf("step %d: errors = %+v, want %q and no change", i, manifest.Errors, step.failure)
					}
					continue
				}
				if len(manifest.Errors) > 0 {
					t.Fatalf("step %d: errors = %+v", i, manifest.Errors)
				}
				for name, want := range step.want {
					if after[name] != want {
						t.Errorf("step %d: %s = \n%s\nwant\n%s", i, name, after[name], want)
					}
				}
				if planned := applied(before, manifest); !maps.Equal(planned, after) {
					t.Errorf("step %d: the manifest plans %q, Gazelle wrote %q", i, planned, after)
				}
				var notices []string
				for _, notice := range manifest.DepNotices {
					notices = append(notices, notice.Message)
				}
				if !slices.Equal(notices, step.notices) {
					t.Errorf("step %d: notices = %q, want %q", i, notices, step.notices)
				}
				if again := run(); len(again.Files) > 0 || !maps.Equal(buildFiles(t, root), after) {
					t.Errorf("step %d: a second run changes %+v", i, again.Files)
				}
			}
		})
	}
}
