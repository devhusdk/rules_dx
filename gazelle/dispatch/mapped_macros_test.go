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
					failure: "//p/c:own: laxer from //p/c:defs.bzl does not exist; restore the file, or write the rule the macro called and delete the load, and dx applies the # gazelle:map_kind lines",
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
					"p/c/defs.bzl": macro("laxer"), "tools/defs.bzl": macro("mine"),
					app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//tools:defs.bzl", "mine"),
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//tools:defs.bzl", "mine")},
			}},
		},
		{
			name: "an aliased macro whose file is gone",
			steps: []step{{
				write: files{app: "# gazelle:alias_kind mine cc_library\n\n" + target("//tools:defs.bzl", "mine")},
				want:  files{app: "# gazelle:alias_kind mine cc_library\n\n" + target("//tools:defs.bzl", "mine")},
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
