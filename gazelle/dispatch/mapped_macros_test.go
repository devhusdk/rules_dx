package dispatch

import (
	"bytes"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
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

func runGazelle(t *testing.T, gazelle, root string) common.IntendedManifest {
	t.Helper()
	out := filepath.Join(t.TempDir(), "intended.json")
	cmd := exec.CommandContext(t.Context(), gazelle, "update", "-repo_root="+root)
	cmd.Dir = root
	cmd.Env = append(os.Environ(), common.EnvIntendedManifest+"="+out, common.EnvGenerateMode+"=default", common.EnvGenerateScope+`=[{"element":"//...","dirs":[""],"recursive":true}]`)
	output, err := cmd.CombinedOutput()
	if err != nil && !bytes.Contains(output, []byte("Generation failed")) {
		t.Fatalf("%v\n%s", err, output)
	}
	return readManifest(t, out)
}

func TestRenamedMacrosGetTheSameTargets(t *testing.T) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE_BINARY"))
	if err != nil {
		t.Fatal(err)
	}
	type files = map[string]string
	renameTo := func(prefix string, kinds ...string) string {
		var directives strings.Builder
		for _, kind := range kinds {
			directives.WriteString("# gazelle:map_kind " + kind + " " + prefix + kind + " //tools:defs.bzl\n")
		}
		return directives.String() + "\n"
	}
	rename := func(kinds ...string) string { return renameTo("my_", kinds...) }
	nested := func(name, content string, kinds ...string) files {
		return files{
			"BUILD.bazel":     rename(kinds...),
			"go.mod":          "module example.com/top\n\ngo 1.24\n",
			"top.yaml":        "a: 1\n",
			"app/BUILD.bazel": renameTo("own_", kinds...),
			name:              content,
		}
	}
	directives := regexp.MustCompile(`(?m)^# gazelle:map_kind .*\n+`)
	loads := regexp.MustCompile(`(?m)^load\([^)]*\)\n+`)
	const (
		djangoTest = "from django.test import TestCase\n\n\nclass AccountTest(TestCase):\n    def test_sum(self):\n        self.assertEqual(2, 2)\n"
		page       = "<a href=\"/logo.svg\">home</a>\n"
		wrappers   = "load(\"@rules_dx//php:defs.bzl\", \"php_library\")\n\ndef my_filegroup(name, **kwargs):\n    native.filegroup(name = name, **kwargs)\n    native.genrule(name = name + \"_list\", outs = [name + \".yaml\"], cmd = \"touch $@\")\n\ndef my_genrule(name, outs = [], **kwargs):\n    native.genrule(name = name, outs = [name + \".txt\"], cmd = \"touch $@\")\n    native.genrule(name = name + \"_list\", outs = [name + \".yaml\"], cmd = \"touch $@\")\n\ndef my_php(**kwargs):\n    php_library(**kwargs)\n"
		group      = "my_filegroup(\n    name = \"docs\",\n    srcs = [\"o.bin\"],\n)\n"
		site       = "load(\"@rules_dx//markup:defs.bzl\", \"html_library\")\n\nhtml_library(\n    name = \"html_files\",\n    srcs = [\"index.html\"],\n    site_root = \"site\",\n)\n"
	)
	writes := func(directives, own, target, language, library string, sources files) files {
		macro, _, _ := strings.Cut(target, "(")
		written := files{
			"BUILD.bazel":   directives,
			"p/o.bin":       "",
			"p/BUILD.bazel": "load(\"//tools:defs.bzl\", \"" + macro + "\")\nload(\"@rules_dx//" + language + ":defs.bzl\", \"" + language + "_library\")\n\n" + own + target + "\n" + language + "_library(\n" + library + ")\n",
		}
		maps.Copy(written, sources)
		return written
	}
	listed := func(entry string) string {
		return "    name = \"yaml_files\",\n    srcs = [\n        \"a.yaml\",\n        \"" + entry + "\",\n    ],\n"
	}
	yaml := files{"p/a.yaml": "a: 1\n"}
	const alias = "# gazelle:alias_kind my_php php_library\n"
	aliased := func(root, own, file, attrs, more string) files {
		return files{
			"BUILD.bazel":   root,
			"p/a.yaml":      "a: 1\n",
			"p/A.php":       "<?php\nnamespace App;\nclass A {}\n",
			"p/BUILD.bazel": "load(\"" + file + "\", \"my_php\")\n\n" + own + "my_php(\n    name = \"own\",\n" + attrs + ")\n" + more,
		}
	}
	const (
		stale = "    srcs = [\n        \"A.php\",\n        \"B.php\",\n    ],\n"
		gone  = "    srcs = [\"A.php\"],\n    data = [\"gone.txt\"],\n"
	)
	for _, tc := range []struct {
		name   string
		files  files
		remove string
		want   files
	}{
		{
			name: "links below a site root",
			files: files{
				"BUILD.bazel":           rename("html_library"),
				"site/BUILD.bazel":      "",
				"site/logo.svg":         "<svg/>\n",
				"site/docs/BUILD.bazel": site,
				"site/docs/index.html":  page,
			},
			want: files{"site/docs/BUILD.bazel": "links = ["},
		},
		{
			name: "links below a site root in a folder with its own mapping",
			files: files{
				"BUILD.bazel":           rename("html_library", "filegroup"),
				"site/BUILD.bazel":      "# gazelle:map_kind html_library site_html_library //tools:defs.bzl\n",
				"site/logo.svg":         "<svg/>\n",
				"site/docs/BUILD.bazel": site,
				"site/docs/index.html":  page,
			},
			want: files{"site/docs/BUILD.bazel": "links = ["},
		},
		{
			name: "sources of a bundle",
			files: files{
				"BUILD.bazel":   rename("javascript_vite_build", "javascript_types_sources") + "load(\"@rules_dx//javascript:defs.bzl\", \"javascript_vite_build\")\n\njavascript_vite_build(\n    name = \"site\",\n    srcs = [\n        \"index.html\",\n        \":bundle_sources\",\n    ],\n    node_modules = \"//:node_modules\",\n)\n",
				"index.html":    "<!doctype html>\n<script type=\"module\" src=\"/src/main.ts\"></script>\n",
				"package.json":  "{\"name\": \"site\", \"private\": true}\n",
				"tsconfig.json": "{\"compilerOptions\": {\"strict\": true}, \"include\": [\"src\"]}\n",
				"src/main.ts":   "export const main = 1;\n",
			},
			want: files{"BUILD.bazel": "\"bundle_sources\"", "src/BUILD.bazel": "\"types_srcs\""},
		},
		{
			name: "Django tests",
			files: files{
				"BUILD.bazel":                          rename("python_test", "python_library") + "# gazelle:resolve python django @pypi//django\n",
				"site/BUILD.bazel":                     "load(\"@rules_dx//python:defs.bzl\", \"python_test\")\n\npython_test(\n    name = \"django_test\",\n    srcs = [\"manage.py\"],\n    args = [\"test\"],\n    main = \"manage.py\",\n    runner = \"plain\",\n)\n",
				"site/manage.py":                       "",
				"site/accounts/BUILD.bazel":            "",
				"site/accounts/__init__.py":            "",
				"site/accounts/tests/__init__.py":      "",
				"site/accounts/tests/test_accounts.py": djangoTest,
			},
			want: files{"site/accounts/tests/BUILD.bazel": "test_accounts.py"},
		},
		{
			name: "pytest settings",
			files: files{
				"BUILD.bazel":         rename("filegroup", "python_test") + "# gazelle:resolve python pytest @pypi//pytest\n",
				"pytest.ini":          "[pytest]\n",
				"tests/test_marks.py": "import pytest\n\n\ndef test_marks() -> None:\n    assert pytest\n",
			},
			want: files{"BUILD.bazel": "\"pytest_config\"", "tests/BUILD.bazel": "\"//:pytest_config\""},
		},
		{
			name: "a C module for Swift",
			files: files{
				"BUILD.bazel":            rename("cc_library", "swift_interop_hint", "swift_library"),
				"pkg/app/App.swift":      "import CDigest\n\npublic let one = digest(1)\n",
				"pkg/digest/BUILD.bazel": "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\nload(\"@rules_dx//swift:defs.bzl\", \"swift_interop_hint\")\n\nswift_interop_hint(\n    name = \"digest_hint\",\n    module_name = \"CDigest\",\n)\n\ncc_library(\n    name = \"digest\",\n    hdrs = [\"digest.h\"],\n    aspect_hints = [\":digest_hint\"],\n    visibility = [\"//visibility:public\"],\n)\n",
				"pkg/digest/digest.h":    "int digest(int value);\n",
			},
			want: files{"pkg/app/BUILD.bazel": "deps = [\"//pkg/digest\"]"},
		},
		{
			name:  "YAML files under nested mappings",
			files: nested("app/src/lib/m.yaml", "a: 1\n", "yaml_library"),
			want:  files{"BUILD.bazel": "\"top.yaml\"", "app/BUILD.bazel": "\"src/lib/m.yaml\""},
		},
		{
			name:  "C++ files under nested mappings",
			files: nested("app/src/lib/m.cc", "int m() { return 1; }\n", "yaml_library", "cc_library"),
			want:  files{"BUILD.bazel": "\"top.yaml\"", "app/src/lib/BUILD.bazel": "\"m.cc\""},
		},
		{
			name:  "Python files under nested mappings",
			files: nested("app/src/lib/m.py", "A = 1\n", "yaml_library", "python_library"),
			want:  files{"BUILD.bazel": "\"top.yaml\"", "app/src/lib/BUILD.bazel": "\"m.py\""},
		},
		{
			name:  "Go files under nested mappings",
			files: nested("app/src/lib/m.go", "package m\n", "yaml_library", "go_library"),
			want:  files{"BUILD.bazel": "\"top.yaml\"", "app/src/lib/BUILD.bazel": "\"m.go\""},
		},
		{
			name:  "Zig files under nested mappings",
			files: nested("app/src/lib/m.zig", "pub const a = 1;\n", "yaml_library", "zig_library"),
			want:  files{"BUILD.bazel": "\"top.yaml\"", "app/src/lib/BUILD.bazel": "\"m.zig\""},
		},
		{
			name: "dependencies behind two mappings",
			files: files{
				"BUILD.bazel": "# gazelle:map_kind cc_library mid_cc_library //tools:defs.bzl\n# gazelle:map_kind mid_cc_library my_cc_library //tools:defs.bzl\n\n",
				"p/a.cc":      "#include \"q/q.h\"\n",
				"q/q.h":       "int q();\n",
			},
			want: files{"p/BUILD.bazel": "deps = [\"//q\"]"},
		},
		{
			name: "a dependency on a library without sources",
			files: files{
				"BUILD.bazel":   rename("cc_library", "cc_binary"),
				"p/main.cc":     "int main() { return 0; }\n",
				"p/gone.cc":     "int gone() { return 0; }\n",
				"p/BUILD.bazel": "load(\"@rules_dx//cc:defs.bzl\", \"cc_binary\", \"cc_library\")\n\ncc_binary(\n    name = \"main\",\n    srcs = [\"main.cc\"],\n    deps = [\":gone\"],\n)\n\ncc_library(\n    name = \"gone\",\n    srcs = [\"gone.cc\"],\n)\n",
			},
			remove: "p/gone.cc",
			want:   files{"p/BUILD.bazel": "\"main.cc\""},
		},
		{
			name: "a source that nothing includes anymore",
			files: files{
				"BUILD.bazel": rename("cc_library", "filegroup"),
				"p/x.cc":      "int x() { return 1; }\n",
				"q/y.cc":      "#include \"../p/x.cc\"\n",
			},
			remove: "q/y.cc",
			want:   files{"p/BUILD.bazel": "\"x.cc\""},
		},
		{
			name: "written Twirl imports",
			files: files{
				"BUILD.bazel":        rename("twirl_library"),
				"maven_install.json": "{\"version\": \"2\", \"packages\": {\"org.playframework.twirl:twirl-api_2.13\": [\"play.twirl.api\"], \"org.scala-lang.modules:scala-xml_2.13\": [\"scala.xml\"]}}\n",
				"p/a.scala.html":     "<p>a</p>\n",
				"p/BUILD.bazel":      "load(\"@rules_dx//scala:defs.bzl\", \"twirl_library\")\n\ntwirl_library(\n    name = \"p\",\n    srcs = [\"a.scala.html\"],\n    imports = [\"scala.xml._\"],\n)\n",
			},
			want: files{"p/BUILD.bazel": "scala_xml"},
		},
		{
			name: "written PHP data that no source reads",
			files: files{
				"BUILD.bazel":   rename("php_library"),
				"p/A.php":       "<?php\nnamespace App;\nclass A {}\n",
				"p/hand.txt":    "x\n",
				"p/BUILD.bazel": "load(\"@rules_dx//php:defs.bzl\", \"php_library\")\n\nphp_library(\n    name = \"p\",\n    srcs = [\"A.php\"],\n    # read by hand\n    data = [\"hand.txt\"],\n)\n",
			},
			want: files{"p/BUILD.bazel": "# read by hand\n    data = [\"hand.txt\"]"},
		},
		{
			name: "written data that a TypeScript library compiles",
			files: files{
				"BUILD.bazel":   rename("typescript_library"),
				"package.json":  "{}\n",
				"tsconfig.json": "{}\n",
				"p/A.php":       "<?php\nnamespace App;\nclass A {}\n",
				"p/m.ts":        "export const a = 1;\n",
				"p/BUILD.bazel": "load(\"@rules_dx//php:defs.bzl\", \"php_library\")\n\nphp_library(\n    name = \"p\",\n    srcs = [\"A.php\"],\n    data = [\"m.js\"],\n)\n",
			},
			want: files{"p/BUILD.bazel": "data = [\"m.js\"]"},
		},
		{
			name: "a deleted file that HTML links to",
			files: files{
				"BUILD.bazel":   rename("filegroup"),
				"p/i.html":      "<a href=\"x.pdf\">x</a>\n",
				"p/x.pdf":       "x\n",
				"p/o.bin":       "",
				"p/BUILD.bazel": "filegroup(\n    name = \"other\",\n    srcs = [\"o.bin\"],\n)\n",
			},
			remove: "p/x.pdf",
			want:   files{"p/BUILD.bazel": "\"i.html\""},
		},
		{
			name: "a deleted file that Markdown links to",
			files: files{
				"BUILD.bazel":   rename("filegroup"),
				"p/i.md":        "# t\n\n[x](x.pdf)\n",
				"p/x.pdf":       "x\n",
				"p/o.bin":       "",
				"p/BUILD.bazel": "filegroup(\n    name = \"other\",\n    srcs = [\"o.bin\"],\n)\n",
			},
			remove: "p/x.pdf",
			want:   files{"p/BUILD.bazel": "\"i.md\""},
		},
		{
			name: "a deleted file that TypeScript imports",
			files: files{
				"BUILD.bazel":   rename("filegroup"),
				"package.json":  "{}\n",
				"tsconfig.json": "{}\n",
				"p/m.ts":        "import t from \"./d.txt\";\nexport const a = t;\n",
				"p/d.txt":       "x\n",
				"p/o.bin":       "",
				"p/BUILD.bazel": "filegroup(\n    name = \"other\",\n    srcs = [\"o.bin\"],\n)\n",
			},
			remove: "p/d.txt",
			want:   files{"p/BUILD.bazel": "\"m.ts\""},
		},
		{
			name:  "a file that a mapped filegroup also writes",
			files: writes(rename("filegroup"), "", group, "yaml", listed("docs.yaml"), yaml),
			want:  files{"p/BUILD.bazel": "\"docs.yaml\""},
		},
		{
			name:  "a file that no mapped filegroup writes",
			files: writes(rename("filegroup"), "", group, "yaml", listed("gone.yaml"), yaml),
			want:  files{"p/BUILD.bazel": "srcs = [\"a.yaml\"]"},
		},
		{
			name:  "a file that a filegroup mapped in the same file also writes",
			files: writes("", rename("filegroup"), group, "yaml", listed("docs.yaml"), yaml),
			want:  files{"p/BUILD.bazel": "\"docs.yaml\""},
		},
		{
			name:  "a file that a mapped genrule also writes",
			files: writes(rename("genrule"), "", "my_genrule(\n    name = \"docs\",\n    outs = [\"docs.txt\"],\n)\n", "yaml", listed("docs.yaml"), yaml),
			want:  files{"p/BUILD.bazel": "\"docs.yaml\""},
		},
		{
			name:  "a file that a mapped genrule without outs does not write",
			files: writes(rename("genrule"), "", "my_genrule(name = \"g\")\n", "yaml", listed("gone.yaml"), yaml),
			want:  files{"p/BUILD.bazel": "srcs = [\"a.yaml\"]"},
		},
		{
			name:  "Ruby data that a mapped filegroup also writes",
			files: writes(rename("filegroup"), "", group, "ruby", "    name = \"p\",\n    srcs = [\"a.rb\"],\n    data = [\"docs.yaml\"],\n", files{"p/a.rb": "A = 1\n"}),
			want:  files{"p/BUILD.bazel": "data = [\"docs.yaml\"]"},
		},
		{
			name:  "PHP data that a filegroup behind two mappings also writes",
			files: writes("# gazelle:map_kind filegroup mid_filegroup //tools:defs.bzl\n# gazelle:map_kind mid_filegroup my_filegroup //tools:defs.bzl\n\n", "", group, "php", "    name = \"p\",\n    srcs = [\"A.php\"],\n    data = [\"docs.yaml\"],\n", files{"p/A.php": "<?php\nnamespace App;\nclass A {}\n"}),
			want:  files{"p/BUILD.bazel": "data = [\"docs.yaml\"]"},
		},
		{
			name: "an unchecked filegroup behind a macro of another module",
			files: files{
				"BUILD.bazel":   "# gazelle:map_kind filegroup my_filegroup @ext//tools:defs.bzl\n",
				"p/a.yaml":      "a: 1\n",
				"p/b.yaml":      "b: 1\n",
				"p/BUILD.bazel": "filegroup(\n    name = \"raw\",\n    srcs = [\"b.yaml\"],\n    tags = [\n        \"no-format\",\n        \"no-lint\",\n        \"no-typecheck\",\n    ],\n)\n",
			},
			want: files{"p/BUILD.bazel": "srcs = [\"a.yaml\"]"},
		},
		{
			name: "links below a site root of an aliased macro",
			files: files{
				"BUILD.bazel":           "# gazelle:alias_kind my_page html_library\n\n" + rename("yaml_library"),
				"site/BUILD.bazel":      "",
				"site/logo.svg":         "<svg/>\n",
				"site/docs/BUILD.bazel": strings.NewReplacer("@rules_dx//markup:defs.bzl", "@ext//tools:defs.bzl", "html_library", "my_page").Replace(site),
				"site/docs/index.html":  page,
			},
			want: files{"site/docs/BUILD.bazel": "    srcs = [\"index.html\"],\n    site_root = \"site\",\n    visibility"},
		},
		{
			name:  "a deleted source in an aliased macro",
			files: aliased("", alias+"\n", "//tools:defs.bzl", stale, ""),
			want:  files{"p/BUILD.bazel": "srcs = [\"A.php\"]"},
		},
		{
			name:  "a deleted source in a macro aliased in the parent folder",
			files: aliased(alias, "", "//tools:defs.bzl", stale, ""),
			want:  files{"p/BUILD.bazel": "srcs = [\"A.php\"]"},
		},
		{
			name:  "a deleted source in an aliased macro of another module",
			files: aliased(alias, "", "@ext//tools:defs.bzl", stale, ""),
			want:  files{"p/BUILD.bazel": "srcs = [\"A.php\"]"},
		},
		{
			name:  "a deleted source in an aliased macro beside a mapped rule",
			files: aliased(alias+"\n"+rename("yaml_library"), "", "//tools:defs.bzl", stale, ""),
			want:  files{"p/BUILD.bazel": "srcs = [\"A.php\"]"},
		},
		{
			name:  "PHP data that an aliased macro of another module may write",
			files: aliased(alias, "", "@ext//tools:defs.bzl", gone, ""),
			want:  files{"p/BUILD.bazel": "data = [\"gone.txt\"]"},
		},
		{
			name:  "PHP data that an aliased macro of a mapped rule may write",
			files: aliased(alias+"\n"+rename("php_library"), "", "//tools:defs.bzl", gone, ""),
			want:  files{"p/BUILD.bazel": "data = [\"gone.txt\"]"},
		},
		{
			name:  "a YAML file that an aliased macro of another module may write",
			files: aliased(alias+"\n"+rename("yaml_library"), "", "@ext//tools:defs.bzl", "    srcs = [\"A.php\"],\n", "\nyaml_library(\n    name = \"yaml_files\",\n    srcs = [\n        \"a.yaml\",\n        \"gone.yaml\",\n    ],\n)\n"),
			want:  files{"p/BUILD.bazel": "\"gone.yaml\""},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			targets := func(mapped bool) files {
				root := t.TempDir()
				treetest.Write(t, root, files{"MODULE.bazel": "", "tools/BUILD.bazel": "", "tools/defs.bzl": wrappers})
				written := maps.Clone(tc.files)
				if !mapped {
					for name, content := range written {
						written[name] = directives.ReplaceAllString(content, "")
					}
				}
				treetest.Write(t, root, written)
				runTwice := func() files {
					before := buildFiles(t, root)
					first := runGazelle(t, gazelle, root)
					after := buildFiles(t, root)
					if planned := applied(before, first); !maps.Equal(planned, after) {
						t.Errorf("mapped = %v: plan = %q, files = %q", mapped, planned, after)
					}
					second := runGazelle(t, gazelle, root)
					if len(first.Errors)+len(second.Errors) > 0 {
						t.Fatalf("mapped = %v: errors = %+v, then %+v", mapped, first.Errors, second.Errors)
					}
					if again := buildFiles(t, root); len(second.Files) > 0 || !maps.Equal(again, after) {
						t.Errorf("mapped = %v: a second run changes %q to %q", mapped, after, again)
					}
					return after
				}
				after := runTwice()
				if tc.remove != "" {
					if failed := os.Remove(filepath.Join(root, tc.remove)); failed != nil {
						t.Fatal(failed)
					}
					after = runTwice()
				}
				for name, content := range after {
					content = loads.ReplaceAllString(directives.ReplaceAllString(content, ""), "")
					after[name] = strings.TrimSpace(strings.NewReplacer("site_html_library(", "html_library(", "\nmy_", "\n", "\nown_", "\n").Replace("\n" + content))
				}
				return after
			}
			plain, renamed := targets(false), targets(true)
			for name, want := range tc.want {
				if !strings.Contains(plain[name], want) {
					t.Errorf("%s = \n%s\nwant it to contain %s", name, plain[name], want)
				}
			}
			for name, want := range plain {
				if renamed[name] != want {
					t.Errorf("%s with renamed macros = \n%s\nwant\n%s", name, renamed[name], want)
				}
			}
		})
	}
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
		generated  = "\ncc_library(\n    name = \"c\",\n    srcs = [\"b.cc\"],\n    visibility = [\"//visibility:public\"],\n)\n"
		alias      = "load(\"//p/c:defs.bzl\", laxer = \"mine\")\n"
		plain      = "@rules_dx//cc:defs.bzl"
		stays      = "//p/c:own: lax from //p:defs.bzl stays, but # gazelle:map_kind gives this folder lax from //n:x.bzl; to use that, change the target and its load"
		named      = "load(\"//p:defs.bzl\", \"lax\", \"wrap\")\n\nwrap(\n    name = \"own\",\n    macros = [lax],\n)\n"
		program    = "int main() { return 0; }\n"
		app        = "p/c/BUILD.bazel"
		unloaded   = "# keep\ncc_library(\n    name = \"own\",\n    srcs = [\"a.cc\"],\n)\n"
		groups     = "# keep\nfilegroup(name = \"first\")\n\nfilegroup(name = \"second\")\n"
		deep       = "p/c/deep/BUILD.bazel"
		foreign    = "load(\"@rules_cc//cc:defs.bzl\", \"cc_library\")\nload(\"@rules_dx//cc:defs.bzl\", \"cc_test\")\n\ncc_library(\n    name = \"z\",\n    srcs = [\"z.cc\"],\n)\n\ncc_test(\n    name = \"own\",\n    srcs = [\n        \"gone.cc\",\n        \"z_test.cc\",\n    ],\n)\n"
		keptHeader = "load(\"//p:defs.bzl\", \"lax\")\n\n# keep\nlax(\n    name = \"own\",\n    hdrs = [\"a.h\"],\n)\n"
		wrapper    = "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\ndef %s(**kwargs):\n    cc_library(**kwargs)\n"
	)
	macro := func(name string) string { return strings.ReplaceAll(wrapper, "%s", name) }
	mapKind := func(kind, name, file string) string {
		return "# gazelle:map_kind " + kind + " " + name + " " + file + "\n\n"
	}
	target := func(file, name string) string {
		return "load(\"" + file + "\", \"" + name + "\")\n\n" + name + "(\n    name = \"own\",\n    srcs = [\"a.cc\"],\n    copts = [\"-Wall\"],\n    tags = [\"mine\"],\n    visibility = [\"//visibility:public\"],\n    deps = [\"//q\"],\n)\n"
	}
	yamlFiles := func(name string) string {
		return "load(\"@rules_dx//core:defs.bzl\", \"starlark_library\")\nload(\"//p:defs.bzl\", \"" + name + "\")\n\n" + name + "(\n    name = \"yaml_files\",\n    srcs = [\"a.yml\"],\n    tags = [\"mine\"],\n    visibility = [\"//visibility:public\"],\n)\n\nstarlark_library(\n    name = \"starlark_files\",\n    srcs = [\"BUILD.bazel\"],\n    visibility = [\"//visibility:public\"],\n)\n"
	}
	goTest := func(file, name string) string {
		return "load(\"" + file + "\", \"" + name + "\")\n\n" + name + "(\n    name = \"c_test\",\n    size = \"small\",\n    srcs = [\"a_test.go\"],\n    tags = [\"mine\"],\n)\n"
	}
	pair := func(library, binary, file string) string {
		return "# gazelle:map_kind cc_binary " + binary + " " + file + "\n" + mapKind("cc_library", library, file)
	}
	both := func(file, library, binary string) string {
		return strings.Replace(target(file, library), "\")\n", "\", \""+binary+"\")\n", 1) + "\n" + binary + "(\n    name = \"main\",\n    srcs = [\"main.cc\"],\n)\n"
	}
	base := files{
		"MODULE.bazel":  "",
		"BUILD.bazel":   "# gazelle:lang dx_dispatch,cc\n",
		"p/BUILD.bazel": mapKind("cc_library", "lax", "//p:defs.bzl"),
		"p/defs.bzl":    macro("lax"),
		"p/c/a.cc":      "#include \"q/q.h\"\n",
		"q/q.h":         "",
	}
	kept := func(content, kind string) string {
		return strings.Replace(content, "\n"+kind+"(\n", "\n# keep\n"+kind+"(\n", 1)
	}
	other := func(name string) string {
		return "\n" + name + "(\n    name = \"other\",\n    hdrs = [\"b.h\"],\n)\n"
	}
	shared := func(users, name, file, wanted string) string {
		return users + ": " + name + " from " + file + " stays, because a target marked # keep uses it; to use " + name + " from " + wanted + ", load it through a macro with its own name"
	}
	rules := strings.Replace(both("//p:defs.bzl", "cc_library", "cc_binary"), "\"cc_library\", \"cc_binary\"", "\"cc_binary\", \"cc_library\"", 1)
	inUse := func(use string) string {
		return mapKind("cc_library", "lax", "//n:x.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "\"lax\"", "\"lax\", \"wrap\"", 1) + "\n" + use + "\nwrap(name = \"last\")\n"
	}
	malformed := func(file string) string {
		return "dx cannot use the label " + file + "; write it as //folder:file.bzl"
	}
	var badLabels []step
	for _, file := range []string{"p:defs.bzl", "/p:defs.bzl", "sub//p:defs.bzl", "@a!b//p:defs.bzl", "//p:defs", "//p", "//p/:defs.bzl", "//p:../p/defs.bzl", "//p:a:b.bzl", "//p:a\\b.bzl", "//p/é:defs.bzl"} {
		badLabels = append(badLabels, step{
			write:   files{app: mapKind("cc_library", "lax", file)},
			failure: "# gazelle:map_kind cc_library lax " + file + " applies to //p/c, but " + malformed(file),
		})
	}
	var sameNames []step
	for _, from := range []struct {
		file, left string
		notices    []string
	}{
		{file: "//p:defs.bzl"},
		{
			file:    "//gone:x.bzl",
			left:    "load(\"//gone:x.bzl\", \"go_test\")\n",
			notices: []string{"p/c/BUILD.bazel loads //gone:x.bzl, but gone/x.bzl does not exist; create it, or correct the label"},
		},
	} {
		for _, directives := range []string{
			mapKind("go_test", "lax", "//p:defs.bzl"),
			"# gazelle:map_kind go_test mid //p:defs.bzl\n" + mapKind("mid", "lax", "//p:defs.bzl"),
		} {
			sameNames = append(sameNames, step{
				write: files{
					"BUILD.bazel":   "# gazelle:lang dx_dispatch,go\n" + directives,
					"go.mod":        "module example.com/top\n\ngo 1.24\n",
					"p/BUILD.bazel": "",
					"p/defs.bzl":    strings.NewReplacer("//cc:", "//go:", "\"cc_library\"", "_test = \"go_test\"", "cc_library(", "_test(").Replace(macro("lax") + "\ndef go_test(**kwargs):\n    cc_library(**kwargs)\n"),
					"p/c/a_test.go": "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n",
					app:             goTest(from.file, "go_test"),
				},
				want:    files{app: from.left + goTest("//p:defs.bzl", "lax")},
				notices: from.notices,
			})
		}
	}
	missing := []string{"p/c/BUILD.bazel loads //gone:x.bzl, but gone/x.bzl does not exist; create it, or correct the label"}
	wraps := func(language, kind string, names ...string) string {
		content := "load(\"@rules_dx//" + language + ":defs.bzl\", wrapped = \"" + kind + "\")\n"
		for _, name := range names {
			content += "\ndef " + name + "(**kwargs):\n    wrapped(**kwargs)\n"
		}
		return content
	}
	embedded := func(directives, folder, file, name string, notices []string) step {
		content := folder + "load(\"@rules_dx//go:defs.bzl\", \"go_test\")\nload(\"" + file + "\", \"" + name + "\")\n\n# keep\n" + name + "(\n    name = \"c\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/top/p/c\",\n)\n\ngo_test(\n    name = \"c_test\",\n    srcs = [\"a_test.go\"],\n    embed = [\":c\"],\n)\n"
		return step{
			write: files{
				"BUILD.bazel":   "# gazelle:lang dx_dispatch,go\n" + directives,
				"go.mod":        "module example.com/top\n\ngo 1.24\n",
				"p/BUILD.bazel": "",
				"p/defs.bzl":    wraps("go", "go_library", "go_library", "lax", "laxer", "mid"),
				"p/c/a.go":      "package c\n\nfunc A() {}\n",
				"p/c/a_test.go": "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) { A() }\n",
				app:             content,
			},
			want:    files{app: content},
			notices: notices,
		}
	}
	demo := mapKind("julia_library", "lax", "//p:defs.bzl") + "load(\"@rules_dx//julia:defs.bzl\", \"julia_test\")\nload(\"//p:defs.bzl\", \"julia_library\")\n\n# keep\njulia_library(\n    name = \"Demo\",\n    srcs = [\"src/Demo.jl\"],\n    data = [\"Project.toml\"],\n)\n\njulia_test(\n    name = \"Demo_test\",\n    srcs = [\"test/runtests.jl\"],\n    tags = [\"mine\"],\n    deps = [\":Demo\"],\n)\n"
	keptNames := []step{
		embedded("", mapKind("go_library", "laxer", "//p:defs.bzl"), "//p:defs.bzl", "go_library", nil),
		embedded("", mapKind("go_library", "laxer", "//p:defs.bzl"), "//gone:x.bzl", "go_library", missing),
		embedded(mapKind("go_library", "go_library", "//p:defs.bzl"), mapKind("go_library", "laxer", "//p:defs.bzl"), "//p:defs.bzl", "go_library", nil),
		embedded(mapKind("go_library", "go_library", "//p:defs.bzl"), mapKind("go_library", "laxer", "//p:defs.bzl"), "//gone:x.bzl", "go_library", missing),
		embedded(mapKind("go_library", "lax", "//p:defs.bzl"), mapKind("go_library", "laxer", "//p:defs.bzl"), "//p:defs.bzl", "lax", nil),
		embedded("# gazelle:map_kind go_library mid //p:defs.bzl\n"+mapKind("mid", "lax", "//p:defs.bzl"), "", "//p:defs.bzl", "mid", nil),
		embedded("# gazelle:map_kind go_library mid //p:defs.bzl\n"+mapKind("mid", "lax", "//p:defs.bzl"), "", "//gone:x.bzl", "mid", missing),
	}
	keptJulia := step{
		write: files{
			"BUILD.bazel":          "# gazelle:lang dx_dispatch,julia\n",
			"p/BUILD.bazel":        "",
			"p/defs.bzl":           wraps("julia", "julia_library", "julia_library", "lax"),
			"p/c/Project.toml":     "name = \"Demo\"\nuuid = \"00000000-0000-0000-0000-000000000001\"\nversion = \"0.1.0\"\n",
			"p/c/src/Demo.jl":      "module Demo\nend\n",
			"p/c/test/runtests.jl": "using Demo\n",
			app:                    demo,
		},
		want: files{app: demo},
	}
	const project = "<Project Sdk=\"Microsoft.NET.Sdk\"></Project>\n"
	documents := []struct{ language, kind, name, file, content string }{
		{"core", "json_library", "json_files", "a.json", "{}\n"},
		{"markdown", "markdown_library", "markdown_files", "a.md", "# Title\n"},
		{"core", "xml_library", "xml_files", "Lib.csproj", project},
		{"core", "yaml_library", "yaml_files", "a.yaml", "a: 1\n"},
	}
	documentKinds := func(prefix string) string {
		var directives strings.Builder
		for _, document := range documents {
			directives.WriteString("# gazelle:map_kind " + document.kind + " " + prefix + document.kind + " //p:defs.bzl\n")
		}
		return directives.String() + "\n"
	}
	const starlarkFiles = "\nstarlark_library(\n    name = \"starlark_files\",\n    srcs = [\"BUILD.bazel\"],\n    visibility = [\"//visibility:public\"],\n)\n"
	documentTargets := func(prefix string) string {
		var symbols, targets strings.Builder
		for _, document := range documents {
			symbols.WriteString(", \"" + prefix + document.kind + "\"")
			targets.WriteString("\n" + prefix + document.kind + "(\n    name = \"" + document.name + "\",\n    srcs = [\"" + document.file + "\"],\n    tags = [\"mine\"],\n    visibility = [\"//visibility:public\"],\n)\n")
		}
		return documentKinds("sub_") + "load(\"@rules_dx//core:defs.bzl\", \"starlark_library\")\nload(\"//p:defs.bzl\"" + symbols.String() + ")\n" + targets.String() + starlarkFiles
	}
	var referenced []step
	for _, from := range []struct{ folder, gone string }{{"app", ""}, {"web", "app/Main.csproj"}} {
		written := files{
			"BUILD.bazel":                "# gazelle:lang dx_dispatch,csharp,ownership\n" + documentKinds("my_"),
			"lib/BUILD.bazel":            documentTargets("my_"),
			from.folder + "/Main.cs":     "class Main {}\n",
			from.folder + "/Main.csproj": "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <ItemGroup>\n    <ProjectReference Include=\"..\\lib\\Lib.csproj\" />\n  </ItemGroup>\n</Project>\n",
		}
		var macros strings.Builder
		for _, document := range documents {
			written["lib/"+document.file] = document.content
			macros.WriteString(strings.ReplaceAll(wraps(document.language, document.kind, "my_"+document.kind, "sub_"+document.kind), "wrapped", "_"+document.kind))
		}
		written["p/defs.bzl"] = macros.String()
		next := step{write: written, want: files{"lib/BUILD.bazel": documentTargets("sub_")}}
		if from.gone != "" {
			next.remove = []string{from.gone}
		}
		referenced = append(referenced, next)
	}
	var fallbacks []step
	for _, language := range []struct{ name, source, attrs, first, added string }{
		{"go", "package c\n", "    importpath = \"example.com/top/p/c\",\n", "    srcs = [\"a.go\"],\n", "    srcs = [\n        \"a.go\",\n        \"b.go\",\n    ],\n"},
		{"python", "A = 1\n", "    imports = [\".\"],\n", "    srcs = [\"a.py\"],\n", ""},
	} {
		extension := map[string]string{"go": ".go", "python": ".py"}[language.name]
		kind := language.name + "_library"
		written := func(srcs, more string) string {
			return mapKind(kind, "lax", "//p:defs.bzl") + "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"a\",\n" + srcs + language.attrs + "    visibility = [\"//visibility:public\"],\n)\n" + more
		}
		after := written(language.added, "")
		if language.added == "" {
			after = written(language.first, "\nlax(\n    name = \"b\",\n    srcs = [\"b.py\"],\n"+language.attrs+"    visibility = [\"//visibility:public\"],\n)\n")
		}
		const create = "GLOB\n    KIND(name = name, srcs = srcs, **kwargs)\n"
		expand := strings.NewReplacer("GLOB", "native.glob([\"*"+extension+"\"])", "KIND", kind)
		for _, body := range []string{
			"    srcs = kwargs.pop(\"srcs\", None)\n    if not srcs:\n        srcs = " + create,
			"    srcs = kwargs.pop(\"srcs\", [])\n    if len(srcs) == 0:\n        srcs = " + create,
			"    srcs = kwargs.pop(\"srcs\")\n    if native.existing_rule(\"all\"):\n        srcs = " + create,
			"    srcs = kwargs.pop(\"srcs\") if \"srcs\" in kwargs else " + create,
			"    srcs = (\"srcs\" in kwargs and kwargs.pop(\"srcs\")) or " + create,
			"    kwargs.setdefault(\"tags\", []).append(\"x\")\n    KIND(name = name, **dict({\"srcs\": GLOB}, **kwargs))\n",
		} {
			fallbacks = append(fallbacks,
				step{
					write: files{
						"BUILD.bazel":       "# gazelle:lang dx_dispatch," + language.name + "\n",
						"go.mod":            "module example.com/top\n\ngo 1.24\n",
						"p/defs.bzl":        "load(\"@rules_dx//" + language.name + ":defs.bzl\", \"" + kind + "\")\n\ndef lax(name, **kwargs):\n" + expand.Replace(body),
						"p/c/a" + extension: language.source,
						app:                 written(language.first, ""),
					},
					want: files{app: written(language.first, "")},
				},
				step{write: files{"p/c/b" + extension: language.source}, want: files{app: after}},
				step{remove: []string{"p/c/b" + extension}},
			)
		}
	}
	unitTested := func(content string) string {
		return content + "\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n"
	}
	const crateLibrary = "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\")\nload(\"//p:defs.bzl\", \"lax\")\n\nrust_library(\n    name = \"c\",\n    srcs = [\"src/lib.rs\"],\n    visibility = [\"//visibility:public\"],\n)\n\nlax(\n    name = \"c_test\",\n    crate = \":c\",\n)\n"
	ended := []step{
		{
			write: files{
				"BUILD.bazel":     "# gazelle:lang dx_dispatch,rust\n",
				"p/BUILD.bazel":   mapKind("rust_test", "lax", "//p:defs.bzl"),
				"p/defs.bzl":      "load(\"@rules_dx//rust:defs.bzl\", \"rust_test\")\n\ndef lax(name, srcs = None, **kwargs):\n    rust_test(name = name, srcs = srcs or native.glob([\"src/**/*.rs\"]), **kwargs)\n",
				"p/c/src/main.rs": unitTested("fn main() {}\n"),
				app:               crateLibrary,
			},
			remove: []string{"p/c/a.cc"},
			want:   files{app: "load(\"@rules_dx//rust:defs.bzl\", \"rust_binary\")\nload(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_test\",\n    crate = \":c_bin\",\n)\n\nrust_binary(\n    name = \"c_bin\",\n    srcs = [\"src/main.rs\"],\n    crate_name = \"c\",\n)\n"},
		},
		{
			write: files{"p/c/src/lib.rs": unitTested("pub fn f() {}\n"), "p/c/src/main.rs": "fn main() {}\n", app: crateLibrary},
			want:  files{app: strings.Replace(crateLibrary, "\"rust_library\"", "\"rust_binary\", \"rust_library\"", 1) + "\nrust_binary(\n    name = \"c_bin\",\n    srcs = [\"src/main.rs\"],\n    crate_name = \"c\",\n)\n"},
		},
		{
			write:  files{"p/defs.bzl": "load(\"@rules_dx//rust:defs.bzl\", \"rust_test\")\n\ndef lax(name, **kwargs):\n    rust_test(name = name, **kwargs)\n    rust_test(name = name + \"_extra\", srcs = [\"src/main.rs\"])\n", app: crateLibrary},
			remove: []string{"p/c/src/lib.rs"},
			want:   files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_test\",\n    crate = \":c\",\n)\n"},
		},
		{
			write: files{
				"BUILD.bazel":   "# gazelle:lang dx_dispatch,go\n",
				"go.mod":        "module example.com/top\n\ngo 1.24\n",
				"p/BUILD.bazel": mapKind("go_library", "lax", "//p:defs.bzl"),
				"p/defs.bzl":    "load(\"@rules_dx//go:defs.bzl\", \"go_library\", \"go_test\")\n\ndef lax(name, **kwargs):\n    go_library(name = name, **kwargs)\n    go_test(name = name + \"_test\", srcs = [\"a_test.go\"])\n",
				"p/c/a_test.go": "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n",
				app:             "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/top/p/c\",\n)\n",
			},
			remove: []string{"p/c/src/main.rs"},
			want:   files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/top/p/c\",\n)\n"},
		},
		{
			write: files{"p/c/b.go": "package c\n"},
			want:  files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    srcs = [\"b.go\"],\n    importpath = \"example.com/top/p/c\",\n    visibility = [\"//visibility:public\"],\n)\n"},
		},
		{
			write: files{
				"BUILD.bazel":   "# gazelle:lang dx_dispatch,elixir,ownership\n",
				"p/BUILD.bazel": mapKind("elixir_app", "lax", "//p:defs.bzl"),
				"p/defs.bzl":    "load(\"@rules_dx//elixir:defs.bzl\", \"elixir_app\")\n\ndef lax(name, srcs = None, **kwargs):\n    elixir_app(name = name, srcs = srcs or native.glob([\"**\"]), **kwargs)\n",
				"p/c/mix.exs":   "defmodule C.MixProject do\n  use Mix.Project\n\n  def project do\n    [app: :c, version: \"0.1.0\"]\n  end\nend\n",
				"p/c/lib/c.ex":  "defmodule C do\nend\n",
				app:             "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_app\",\n    app_name = \"c\",\n    app_version = \"9.9.9\",\n)\n",
			},
			remove: []string{"p/c/a_test.go", "p/c/b.go", "go.mod"},
			want:   files{app: "load(\"@rules_dx//core:defs.bzl\", \"starlark_library\")\nload(\"@rules_dx//elixir:defs.bzl\", \"elixir_library\")\nload(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_app\",\n    srcs = [\"lib/c.ex\"],\n    app_name = \"c\",\n    app_version = \"9.9.9\",\n    visibility = [\"//visibility:public\"],\n)\n\nstarlark_library(\n    name = \"starlark_files\",\n    srcs = [\"BUILD.bazel\"],\n    visibility = [\"//visibility:public\"],\n)\n\nelixir_library(\n    name = \"elixir_files\",\n    srcs = [\"mix.exs\"],\n    visibility = [\"//visibility:public\"],\n)\n"},
		},
		{
			write: files{
				"BUILD.bazel":         "# gazelle:lang dx_dispatch,cc,elixir\n",
				"p/c/n.cc":            "int n() { return 0; }\n",
				"p/c/test/c_test.exs": "defmodule CTest do\n  use ExUnit.Case\nend\n",
				app:                   "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_app\",\n    app_name = \"c\",\n    app_version = \"9.9.9\",\n)\n",
			},
			want: files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\nload(\"@rules_dx//elixir:defs.bzl\", \"elixir_test\")\nload(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c_app\",\n    srcs = [\"lib/c.ex\"],\n    app_name = \"c\",\n    app_version = \"9.9.9\",\n    visibility = [\"//visibility:public\"],\n)\n\ncc_library(\n    name = \"c\",\n    srcs = [\"n.cc\"],\n    visibility = [\"//visibility:public\"],\n)\n\nelixir_test(\n    name = \"c_test\",\n    srcs = [\"test/c_test.exs\"],\n    deps = [\":c_app\"],\n)\n"},
		},
	}
	var emptied []step
	for _, removed := range []struct {
		name, language, kind, attrs string
		files                       files
		failure                     string
	}{
		{name: "crate", language: "rust", kind: "rust_library", attrs: "    srcs = [\"src/lib.rs\"],\n"},
		{name: "addon", language: "javascript", kind: "javascript_extension", attrs: "    srcs = [\"a.cc\"],\n"},
		{name: "loaded", language: "php", kind: "php_library", attrs: "    autoload_files = [\"a.php\"],\n", files: files{"composer.json": "{\"autoload\": {\"files\": [\"a.php\"]}}\n"}},
		{
			name: "yaml_files", language: "core", kind: "yaml_library", attrs: "    srcs = [\"a.yaml\"],\n",
			files: files{"a.yaml": "a: 1\n"},
		},
		{
			name: "project", language: "csharp", kind: "csharp_test", attrs: "    srcs = [\"ATests.cs\"],\n",
			files:   files{"B.cs": "class B {}\n", "Lib.csproj": project},
			failure: "target name \"project\" is claimed by generated csharp_library(project) and existing csharp_test",
		},
	} {
		content := "# gazelle:exclude a.yaml\n# gazelle:exclude composer.json\n# gazelle:exclude Lib.csproj\n" + mapKind(removed.kind, "lax", "//"+removed.name+":defs.bzl") + "load(\"@rules_dx//core:defs.bzl\", \"starlark_library\")\nload(\"//" + removed.name + ":defs.bzl\", \"lax\")\n\nlax(\n    name = \"" + removed.name + "\",\n" + removed.attrs + ")\n" + strings.Replace(starlarkFiles, "[\"BUILD.bazel\"]", "[\n        \"BUILD.bazel\",\n        \"defs.bzl\",\n    ]", 1)
		written := files{
			"BUILD.bazel":                 "# gazelle:lang dx_dispatch,cc,csharp,php,rust,ownership\n",
			removed.name + "/BUILD.bazel": content,
			removed.name + "/defs.bzl":    "load(\"@rules_dx//core:defs.bzl\", \"json_library\")\nload(\"@rules_dx//" + removed.language + ":defs.bzl\", \"" + removed.kind + "\")\n\ndef lax(name, **kwargs):\n    " + removed.kind + "(name = name, **kwargs)\n    json_library(name = name + \"_json\", srcs = [\"z.json\"])\n",
			removed.name + "/z.json":      "{}\n",
		}
		for name, text := range removed.files {
			written[removed.name+"/"+name] = text
		}
		emptied = append(emptied, step{write: written, want: files{removed.name + "/BUILD.bazel": content}, failure: removed.failure})
	}
	for _, removed := range []struct{ name, defs, kind, attrs, load, gone, stays string }{
		{
			name: "c_cc_proto", defs: "cc:proto.bzl", kind: "cc_proto_library", attrs: "proto = \":c_proto\"",
			gone: "load(\"@rules_dx//protobuf:defs.bzl\", \"protobuf_library\")\n\nprotobuf_library(\n    name = \"c_proto\",\n    srcs = [\"c.proto\"],\n    strip_import_prefix = \"/\",\n)\n",
		},
		{
			name: "c_fbs_cc", defs: "flatbuffers:defs.bzl", kind: "flatbuffers_cc_library", attrs: "deps = [\":c_fbs\"]",
			gone: "load(\"@rules_dx//flatbuffers:defs.bzl\", \"flatbuffers_library\")\n\nflatbuffers_library(\n    name = \"c_fbs\",\n    srcs = [\"c.fbs\"],\n)\n",
		},
		{
			name: "c_test", defs: "zig:defs.bzl", kind: "zig_test", attrs: "module = \":c\"",
			load: "load(\"@rules_dx//zig:defs.bzl\", \"zig_library\")\n", stays: "zig_library(\n    name = \"c\",\n    main = \"c.zig\",\n    visibility = [\"//visibility:public\"],\n)\n\n",
		},
	} {
		folder := "bound/" + removed.name
		load := removed.load + "load(\"//bound/" + removed.name + ":defs.bzl\", \"lax\")\n\n"
		call := "lax(\n    name = \"" + removed.name + "\",\n    " + removed.attrs + ",\n)\n"
		written := files{
			"BUILD.bazel":             "# gazelle:lang dx_dispatch,cc,flatbuffers,protobuf,zig\n",
			"MODULE.bazel":            "bazel_dep(name = \"rules_cc\", version = \"0.0.0\")\n",
			folder + "/BUILD.bazel":   mapKind(removed.kind, "lax", "//"+folder+":defs.bzl") + removed.gone + load + removed.stays + call,
			folder + "/defs.bzl":      "load(\"@rules_dx//" + removed.defs + "\", \"" + removed.kind + "\")\nload(\"@rules_dx//cc:defs.bzl\", \"cc_test\")\n\ndef lax(name, **kwargs):\n    " + removed.kind + "(name = name, **kwargs)\n    cc_test(name = name + \"_smoke\", srcs = [\"smoke_test.cc\"])\n",
			folder + "/smoke_test.cc": program,
		}
		if removed.stays != "" {
			written[folder+"/c.zig"] = "pub const a = 1;\n"
		}
		emptied = append(emptied, step{write: written, want: files{folder + "/BUILD.bazel": mapKind(removed.kind, "lax", "//"+folder+":defs.bzl") + load + removed.stays + call}})
	}
	switched := "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    srcs = [\"a.go\"],\n    importpath = \"example.com/top/p/c\",\n    test = False,\n    visibility = [\"//visibility:public\"],\n)\n"
	switchedOff := step{
		write: files{
			"BUILD.bazel":   "# gazelle:lang dx_dispatch,go\n",
			"go.mod":        "module example.com/top\n\ngo 1.24\n",
			"p/BUILD.bazel": mapKind("go_library", "lax", "//p:defs.bzl"),
			"p/defs.bzl":    "load(\"@rules_dx//go:defs.bzl\", \"go_library\", \"go_test\")\n\ndef lax(name, **kwargs):\n    if kwargs.pop(\"test\", True):\n        go_test(name = name + \"_test\", srcs = [\"a_test.go\"])\n    go_library(name = name, **kwargs)\n",
			"p/c/a.go":      "package c\n",
			"p/c/a_test.go": "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n",
			app:             switched,
		},
		want: files{app: "load(\"@rules_dx//go:defs.bzl\", \"go_test\")\n" + switched + "\ngo_test(\n    name = \"c_test\",\n    srcs = [\"a_test.go\"],\n    embed = [\":c\"],\n)\n"},
	}
	var wrappers []step
	for _, language := range []struct {
		name, source, test, attrs string
		uncovered                 func(content, name string) string
	}{
		{"cc", "int a() { return 0; }\n", program, "", func(content, name string) string {
			if name == "lax" {
				content = strings.Replace(content, "\"strict\")", "\"lax\", \"strict\")", 1)
			}
			return strings.Replace(content, "load(", "load(\"@rules_dx//cc:defs.bzl\", \"cc_test\")\nload(", 1) + "\n" + name + "(\n    name = \"c\",\n    srcs = [\"b.cc\"],\n    visibility = [\"//visibility:public\"],\n)\n\ncc_test(\n    name = \"a_test\",\n    srcs = [\"a_test.cc\"],\n    deps = [\":c\"],\n)\n"
		}},
		{"go", "package c\n\nfunc A() {}\n", "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) { A() }\n", "    importpath = \"example.com/top/p/c\",\n", func(content, _ string) string {
			if !strings.Contains(content, "# keep\n") {
				content = strings.Replace(content, "[\"a.go\"]", "[\n        \"a.go\",\n        \"b.go\",\n    ]", 1)
			}
			return strings.Replace(content, "load(", "load(\"@rules_dx//go:defs.bzl\", \"go_test\")\nload(", 1) + "\ngo_test(\n    name = \"c_test\",\n    srcs = [\"a_test.go\"],\n    embed = [\":own\"],\n)\n"
		}},
	} {
		kind := language.name + "_library"
		written := func(directives, keep, file, name string) string {
			return directives + "load(\"" + file + "\", \"" + name + "\")\n\n" + keep + name + "(\n    name = \"own\",\n    srcs = [\"a." + language.name + "\"],\n" + language.attrs + "    visibility = [\"//visibility:public\"],\n)\n"
		}
		covered := func(content, _ string) string { return content }
		for _, body := range []struct {
			macro string
			want  func(content, name string) string
		}{
			{"    " + kind + "(name = name, **kwargs)\n    " + language.name + "_test(name = \"a_test\", srcs = [\"a_test." + language.name + "\", \"b." + language.name + "\"])\n", covered},
			{"    kwargs.pop(\"srcs\")\n    " + kind + "(name = name, srcs = native.glob([\"*." + language.name + "\"]), **kwargs)\n", language.uncovered},
		} {
			macros := "load(\"@rules_dx//" + language.name + ":defs.bzl\", \"" + kind + "\", \"" + language.name + "_test\")\n"
			for _, name := range []string{"strict", "lax"} {
				macros += "\ndef " + name + "(name, **kwargs):\n" + body.macro
			}
			outer, inner := mapKind(kind, "strict", "//p:defs.bzl"), mapKind(kind, "lax", "//p:defs.bzl")
			for _, use := range []struct{ before, after, name string }{
				{written(inner, "# keep\n", "//p:defs.bzl", "strict"), written(inner, "# keep\n", "//p:defs.bzl", "strict"), "lax"},
				{written("", "# keep\n", "//p:defs.bzl", "strict"), written("", "# keep\n", "//p:defs.bzl", "strict"), "strict"},
				{written(inner, "", "//p:defs.bzl", "strict"), written(inner, "", "//p:defs.bzl", "lax"), "lax"},
				{written(inner, "", "@rules_dx//"+language.name+":defs.bzl", kind), written(inner, "", "//p:defs.bzl", "lax"), "lax"},
			} {
				wrappers = append(wrappers, step{
					write: files{
						"BUILD.bazel":                 "# gazelle:lang dx_dispatch," + language.name + "\n",
						"go.mod":                      "module example.com/top\n\ngo 1.24\n",
						"p/BUILD.bazel":               outer,
						"p/defs.bzl":                  macros,
						"p/c/a." + language.name:      language.source,
						"p/c/b." + language.name:      strings.ReplaceAll(strings.ReplaceAll(language.source, "a()", "b()"), "A()", "B()"),
						"p/c/a_test." + language.name: language.test,
						app:                           use.before,
					},
					want: files{app: body.want(use.after, use.name)},
				})
			}
		}
	}
	for _, tc := range []struct {
		name  string
		steps []step
	}{
		{name: "targets that a folder visited before or after references", steps: referenced},
		{name: "a wrapper that creates a test or globs in place of its sources", steps: wrappers},
		{name: "a new file beside a wrapper that globs only without sources", steps: fallbacks},
		{name: "a test that its wrapper is told to leave out", steps: []step{switchedOff}},
		{name: "rules a local or missing file gives the name of a mapped rule become the macro", steps: sameNames},
		{name: "a test of a kept target whose name a mapping moves", steps: keptNames},
		{name: "a handwritten test of a kept Julia library", steps: []step{keptJulia}},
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
					notices: []string{"p/c/BUILD.bazel loads //p/c:defs.bzl, but p/c/defs.bzl does not exist; create it, or correct the label"},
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
			name: "a wrapper that fills in the sources its target leaves out",
			steps: []step{
				{
					write: files{
						"BUILD.bazel":   "# gazelle:lang dx_dispatch,ocaml\n",
						"p/BUILD.bazel": mapKind("ocaml_binary", "lax", "//p:defs.bzl"),
						"p/defs.bzl":    "load(\"@rules_dx//ocaml:defs.bzl\", \"ocaml_binary\")\n\ndef lax(name, main = None, **kwargs):\n    ocaml_binary(name = name, main = main or name + \".ml\", **kwargs)\n",
						"p/c/tool.ml":   "let () = print_endline \"tool\"\n",
						app:             "load(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"tool\")\n",
					},
					remove: []string{"p/c/a.cc"},
					want:   files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"tool\")\n"},
				},
				{
					write: files{
						"BUILD.bazel":      "# gazelle:lang dx_dispatch,ocaml\n",
						"p/defs.bzl":       "load(\"@rules_dx//ocaml:defs.bzl\", \"ocaml_binary\")\n\ndef lax(name, main = None, **kwargs):\n    ocaml_binary(name = name, main = main or name + \"_main.ml\", **kwargs)\n",
						"p/c/tool_main.ml": "let () = print_endline \"tool\"\n",
						"p/c/a.md":         "# Title\n",
						app:                "load(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"tool\")\n\nlax(\n    name = \"gone\",\n    srcs = [\"a.md\"],\n)\n",
					},
					remove: []string{"p/c/tool.ml"},
					want:   files{app: "load(\"@rules_dx//ocaml:defs.bzl\", \"ocaml_module\")\nload(\"//p:defs.bzl\", \"lax\")\n\nlax(name = \"tool\")\n\nocaml_module(\n    name = \"tool_main\",\n    src = \"tool_main.ml\",\n    visibility = [\"//visibility:public\"],\n)\n"},
				},
				{
					write: files{
						"BUILD.bazel":           "# gazelle:lang dx_dispatch,php\n",
						"p/BUILD.bazel":         mapKind("php_library", "lax", "//p:defs.bzl"),
						"p/defs.bzl":            "load(\"@rules_dx//php:defs.bzl\", \"php_library\")\n\ndef lax(name, srcs = None, **kwargs):\n    php_library(name = name, srcs = srcs or native.glob([\"src/*.php\"]), **kwargs)\n",
						"p/c/src/Keep.php":      "<?php\n\nnamespace Keep;\n\nclass Keep\n{\n}\n",
						"p/c/src/functions.php": "<?php\n\nnamespace Keep;\n\nfunction helper(): Keep\n{\n    return new Keep();\n}\n",
						app:                     "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    autoload_files = [\"src/functions.php\"],\n)\n",
					},
					remove: []string{"p/c/tool_main.ml", "p/c/a.md"},
					want:   files{app: "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"c\",\n    srcs = [\"src/Keep.php\"],\n    autoload_files = [\"src/functions.php\"],\n    visibility = [\"//visibility:public\"],\n)\n"},
				},
			},
		},
		{name: "files that a wrapper stops claiming in the same run", steps: ended},
		{name: "a target without sources whose wrapper makes another target", steps: emptied},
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
					notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write:   files{app: strings.Replace(target("//p/c:gone.bzl", "mine"), "\"mine\"", "mine = \"lax\"", 1)},
					want:    files{app: strings.Replace(target("//p/c:gone.bzl", "mine"), "\"mine\"", "mine = \"lax\"", 1)},
					notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write:   files{app: target("//p/c:gone.bzl", "mine")},
					want:    files{app: target("//p/c:gone.bzl", "mine")},
					notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
				{
					write: files{"p/fixture/BUILD.bazel": "load(\"//p:gone.bzl\", \"fixture\")\n\nfixture(name = \"broken\")\n", app: strings.ReplaceAll(target("", "cc_library"), "load(\"\", \"cc_library\")\n\n", "")},
					want: files{
						"p/fixture/BUILD.bazel": "load(\"//p:gone.bzl\", \"fixture\")\n\nfixture(name = \"broken\")\n",
						app:                     target("//p:defs.bzl", "lax"),
					},
					notices: []string{"p/fixture/BUILD.bazel loads //p:gone.bzl, but p/gone.bzl does not exist; create it, or correct the label"},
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
					notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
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
			name: "a new BUILD file",
			steps: []step{
				{
					write:   files{"BUILD.bazel": "# gazelle:lang dx_dispatch,cc\n" + pair("lax", "laxer", "//old:defs.bzl"), "n/a.cc": "int a() { return 0; }\n", "n/main.cc": program},
					remove:  []string{"p/c/a.cc", "q/q.h"},
					failure: "# gazelle:map_kind cc_binary laxer //old:defs.bzl applies to //n, but old/defs.bzl does not exist; create it, or correct the label",
				},
				{
					write: files{
						"BUILD.bazel":   "# gazelle:lang dx_dispatch,cc\n# gazelle:map_kind cc_binary lax //p:defs.bzl\n" + mapKind("cc_library", "lax", "//old:defs.bzl"),
						"p/BUILD.bazel": "",
					},
					want: files{},
				},
				{
					write: files{
						"BUILD.bazel": "# gazelle:lang dx_dispatch,cc\n" + pair("lax", "laxer", "//old:defs.bzl"), "p/BUILD.bazel": mapKind("cc_binary", "lax", "//p:defs.bzl"),
						"p/n/a.cc": "int a() { return 0; }\n",
					},
					remove:  []string{"n/a.cc", "n/main.cc", "n/BUILD.bazel"},
					failure: "# gazelle:map_kind cc_library lax //old:defs.bzl applies to //p/n, but old/defs.bzl does not exist; create it, or correct the label",
				},
				{
					write:   files{"p/BUILD.bazel": mapKind("cc_binary", "laxer", "//old:defs.bzl")},
					failure: "# gazelle:map_kind cc_library lax //old:defs.bzl applies to //p/n, but old/defs.bzl does not exist; create it, or correct the label",
				},
			},
		},
		{
			name: "two macros in one load that a folder swaps",
			steps: []step{
				{
					write: files{
						"p/BUILD.bazel": pair("lax", "laxer", "//p:defs.bzl"), "p/defs.bzl": macro("lax") + macro("laxer"),
						"n/BUILD.bazel": "", "n/x.bzl": macro("lax") + macro("laxer"), "p/c/main.cc": program,
						app: pair("laxer", "lax", "//n:x.bzl") + both("//p:defs.bzl", "lax", "laxer"),
					},
					want:    files{app: pair("laxer", "lax", "//n:x.bzl") + both("//p:defs.bzl", "lax", "laxer")},
					notices: []string{"//p/c:own, //p/c:main: lax, laxer from //p:defs.bzl stays, but # gazelle:map_kind gives this folder laxer from //n:x.bzl or lax from //n:x.bzl; to use that, change the target and its load"},
				},
				{
					write: files{app: pair("laxer", "lax", "//p:defs.bzl") + both("//p:defs.bzl", "lax", "laxer")},
					want:  files{app: pair("laxer", "lax", "//p:defs.bzl") + both("//p:defs.bzl", "lax", "laxer")},
				},
			},
		},
		{
			name: "a macro that takes the name another one gives up",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": pair("lax", "laxer", "//p:defs.bzl"), "p/defs.bzl": macro("lax") + macro("laxer"),
					"n/BUILD.bazel": "", "n/x.bzl": macro("laxer") + macro("laxest"),
					"p/c/main.cc": program,
					app:           pair("laxer", "laxest", "//n:x.bzl") + both("//p:defs.bzl", "lax", "laxer"),
				},
				want: files{app: pair("laxer", "laxest", "//n:x.bzl") + both("//n:x.bzl", "laxer", "laxest")},
			}},
		},
		{
			name: "a handwritten target beside it uses the new name",
			steps: []step{{
				write: files{
					"p/defs.bzl": macro("lax") + macro("laxer"), "n/BUILD.bazel": "", "n/x.bzl": macro("laxer"),
					"p/c/main.cc": program,
					app:           mapKind("cc_library", "laxer", "//n:x.bzl") + both("//p:defs.bzl", "lax", "laxer"),
				},
				want:    files{app: mapKind("cc_library", "laxer", "//n:x.bzl") + both("//p:defs.bzl", "lax", "laxer")},
				notices: []string{"//p/c:own, //p/c:main: lax, laxer from //p:defs.bzl stays, but # gazelle:map_kind gives this folder laxer from //n:x.bzl; to use that, change the target and its load"},
			}},
		},
		{
			name: "macros that no mapping gave",
			steps: []step{
				{
					write: files{
						"p/c/defs.bzl": macro("laxer"), "p/defs.bzl": macro("lax") + macro("base") + macro("wrap"),
						app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "\"lax\"", "lax = \"base\"", 1),
					},
					want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "\"lax\"", "lax = \"base\"", 1)},
				},
				{
					write:   files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "\n", "\n"+alias, 1)},
					want:    files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(target("//p:defs.bzl", "lax"), "\n", "\n"+alias, 1)},
					notices: []string{"//p/c:own: lax from //p:defs.bzl stays, but # gazelle:map_kind gives this folder laxer from //p/c:defs.bzl; to use that, change the target and its load"},
				},
				{
					write:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + named},
					remove: []string{"p/c/a.cc"},
					want:   files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + named},
				},
				{
					write: files{app: "load(\"@other//:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n"},
					want:  files{app: "load(\"@other//:defs.bzl\", \"lax\")\n\nlax(name = \"own\")\n"},
				},
			},
		},
		{
			name: "a macro that an expression names too",
			steps: []step{{
				write: files{
					"p/c/defs.bzl": macro("laxer"), "p/defs.bzl": macro("lax") + macro("wrap"),
					app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax") + "\nMACROS = {\"lax\": lax}\n",
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "load(\"//p:defs.bzl\", \"lax\")\n" + target("//p/c:defs.bzl", "laxer") + "\nMACROS = {\"lax\": lax}\n"},
			}},
		},
		{
			name: "two loads that both stay",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": "# gazelle:map_kind cc_binary lax //p:defs.bzl\n" + mapKind("cc_library", "lax", "//p:defs.bzl"),
					"p/c/defs.bzl":  macro("laxer") + macro("program"), "p/c/more.bzl": macro("program"), "p/c/main.cc": program,
					app: pair("laxer", "program", "//p/c:defs.bzl") + "load(\"//p/c:more.bzl\", \"program\")\n" + target("//p:defs.bzl", "lax") + "\nprogram(\n    name = \"main\",\n    srcs = [\"main.cc\"],\n)\n",
				},
				notices: []string{
					"//p/c:main: program from //p/c:more.bzl stays, but # gazelle:map_kind gives this folder program from //p/c:defs.bzl; to use that, change the target and its load",
					"//p/c:own: lax from //p:defs.bzl stays, but # gazelle:map_kind gives this folder program from //p/c:defs.bzl or laxer from //p/c:defs.bzl; to use that, change the target and its load",
				},
			}},
		},
		{
			name: "a chain over three folders",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": mapKind("cc_library", "mid", "//p:defs.bzl"),
					app:             mapKind("mid", "lax", "//p:defs.bzl"),
					"p/c/defs.bzl":  macro("laxer"), "p/c/deep/a.cc": "#include \"q/q.h\"\n",
					deep: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax"),
				},
				want: files{deep: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer")},
			}},
		},
		{
			name: "other ways to write a label",
			steps: []step{
				{
					write: files{"MODULE.bazel": "module(name = \"me\")\n", app: mapKind("cc_library", "laxer", "@me//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer"), "p/c/defs.bzl": macro("laxer")},
					want:  files{app: mapKind("cc_library", "laxer", "@me//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer")},
				},
				{
					write: files{"p/c/REPO.bazel": "", app: mapKind("cc_library", "laxer", ":defs.bzl") + target("//p/c:defs.bzl", "laxer")},
					want:  files{app: mapKind("cc_library", "laxer", ":defs.bzl") + target("//p/c:defs.bzl", "laxer")},
				},
			},
		},
		{
			name: "a label that dx cannot parse",
			steps: []step{{
				write:   files{app: target("//p/c:a:b.bzl", "lax")},
				want:    files{app: target("//p/c:a:b.bzl", "lax")},
				notices: []string{"p/c/BUILD.bazel loads //p/c:a:b.bzl, but " + malformed("//p/c:a:b.bzl")},
			}},
		},
		{
			name: "a mapping to a label that Bazel cannot load",
			steps: append(badLabels,
				step{
					write:   files{app: mapKind("cc_library", "lax", "p:defs.bzl") + target("//p:defs.bzl", "lax")},
					failure: "# gazelle:map_kind cc_library lax p:defs.bzl applies to //p/c, but " + malformed("p:defs.bzl"),
				},
				step{
					write:   files{app: mapKind("cc_library", "lax", "//p/:defs.bzl") + "load(\"//p:defs.bzl\", \"OPTS\")\n\nprint(OPTS)\n"},
					failure: "# gazelle:map_kind cc_library lax //p/:defs.bzl applies to //p/c, but " + malformed("//p/:defs.bzl"),
				},
				step{
					write:   files{app: mapKind("cc_library", "lax", "p:defs.bzl") + target("p:defs.bzl", "lax")},
					want:    files{app: mapKind("cc_library", "lax", "p:defs.bzl") + target("p:defs.bzl", "lax")},
					notices: []string{"p/c/BUILD.bazel loads p:defs.bzl, but " + malformed("p:defs.bzl")},
				},
				step{
					write: files{"p/c/defs.bzl": macro("lax"), app: mapKind("cc_library", "lax", "defs.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "lax", "defs.bzl") + target("defs.bzl", "lax")},
				},
				step{
					write: files{"p/defs.scl": macro("lax"), app: mapKind("cc_library", "lax", "//p:defs.scl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "lax", "//p:defs.scl") + target("//p:defs.scl", "lax")},
				},
				step{
					write:   files{app: mapKind("cc_library", "lax", "//p:gonæ.bzl") + target("//p:defs.bzl", "lax")},
					failure: "# gazelle:map_kind cc_library lax //p:gonæ.bzl applies to //p/c, but p/gonæ.bzl does not exist; create it, or correct the label",
				},
				step{
					write: files{"p/é.bzl": macro("lax"), app: mapKind("cc_library", "lax", "//p:é.bzl") + target("//p:defs.bzl", "lax")},
					want:  files{app: mapKind("cc_library", "lax", "//p:é.bzl") + target("//p:\\303\\251.bzl", "lax")},
				},
			),
		},
		{
			name: "two loads of one missing file",
			steps: []step{{
				write:   files{app: "load(\"//p/c:gone.bzl\", \"mine\")\nload(\"//p/c:gone.bzl\", \"yours\")\n\nmine(name = \"own\")\n\nyours(name = \"other\")\n"},
				remove:  []string{"p/c/a.cc"},
				notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
			}},
		},
		{
			name: "a target marked keep",
			steps: []step{
				{
					write: files{"p/c/defs.bzl": macro("laxer"), app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + kept(target("//p:defs.bzl", "lax"), "lax")},
					want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + kept(target("//p:defs.bzl", "lax"), "lax")},
				},
				{
					write: files{"p/c/b.h": "", app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + kept(target("//p:defs.bzl", "lax"), "lax") + other("lax")},
					want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + "load(\"//p:defs.bzl\", \"lax\")\n" + strings.Replace(kept(target("//p/c:defs.bzl", "laxer"), "laxer"), "\nlaxer(", "\nlax(", 1) + other("laxer")},
				},
				{
					write: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + kept(strings.Replace(target("//p:defs.bzl", "lax"), "\nlax(\n", "\nmaybe(\n    lax,\n", 1), "maybe")},
					want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + kept(strings.Replace(target("//p:defs.bzl", "lax"), "\nlax(\n", "\nmaybe(\n    lax,\n", 1), "maybe")},
				},
				{
					write:   files{"n/BUILD.bazel": "", "n/x.bzl": macro("lax"), app: mapKind("cc_library", "lax", "//n:x.bzl") + kept(target("//p:defs.bzl", "lax"), "lax") + other("lax")},
					want:    files{app: mapKind("cc_library", "lax", "//n:x.bzl") + kept(target("//p:defs.bzl", "lax"), "lax") + other("lax")},
					notices: []string{shared("//p/c:other", "lax", "//p:defs.bzl", "//n:x.bzl")},
				},
				{
					write:   files{app: inUse("# keep\nwrap(\n    name = \"wrapped\",\n    macro = lax,\n)\n")},
					remove:  []string{"p/c/b.h"},
					want:    files{app: inUse("# keep\nwrap(\n    name = \"wrapped\",\n    macro = lax,\n)\n")},
					notices: []string{shared("//p/c:own", "lax", "//p:defs.bzl", "//n:x.bzl")},
				},
				{
					write:   files{app: inUse("# keep\n[lax(name = name) for name in [\"x\"]]\n")},
					want:    files{app: inUse("# keep\n[lax(name = name) for name in [\"x\"]]\n")},
					notices: []string{shared("//p/c:own", "lax", "//p:defs.bzl", "//n:x.bzl")},
				},
				{
					write:   files{app: inUse("MACROS = [lax]\n")},
					want:    files{app: inUse("MACROS = [lax]\n")},
					notices: []string{stays},
				},
				{
					write:   files{app: kept(target("//p/c:gone.bzl", "lax"), "lax")},
					want:    files{app: kept(target("//p/c:gone.bzl", "lax"), "lax")},
					notices: []string{"p/c/BUILD.bazel loads //p/c:gone.bzl, but p/c/gone.bzl does not exist; create it, or correct the label"},
				},
			},
		},
		{
			name: "a plain rule marked keep",
			steps: []step{
				{
					write: files{app: kept(target(plain, "cc_library"), "cc_library")},
					want:  files{app: kept(target(plain, "cc_library"), "cc_library")},
				},
				{
					write: files{"p/c/b.h": "", app: kept(target(plain, "cc_library"), "cc_library") + other("cc_library")},
					want:  files{app: strings.Replace(kept(target(plain, "cc_library"), "cc_library"), "\n", "\nload(\"//p:defs.bzl\", \"lax\")\n", 1) + other("lax")},
				},
				{
					write:  files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\n# keep\nmaybe(\n    cc_library,\n    name = \"own\",\n    srcs = [\"a.cc\"],\n)\n"},
					remove: []string{"p/c/b.h"},
					want:   files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\n# keep\nmaybe(\n    cc_library,\n    name = \"own\",\n    srcs = [\"a.cc\"],\n)\n"},
				},
				{
					write: files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\nload(\"//p:defs.bzl\", \"lax\")\n\n# keep\ncc_library(name = \"c\")\n"},
					want:  files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\nload(\"//p:defs.bzl\", \"lax\")\n\n# keep\ncc_library(name = \"c\")\n"},
				},
			},
		},
		{
			name: "a kept rule and a macro of the same name",
			steps: []step{
				{
					write: files{
						"p/BUILD.bazel": pair("cc_library", "cc_binary", "//p:defs.bzl"),
						"p/c/main.cc":   program,
						app:             kept(rules, "cc_binary"),
					},
					want: files{app: kept(rules, "cc_binary")},
				},
				{
					write: files{app: kept(rules, "cc_library")},
					want:  files{app: kept(rules, "cc_library")},
				},
				{
					write:   files{"p/BUILD.bazel": mapKind("cc_library", "cc_library", "//p:defs.bzl"), "p/c/b.cc": "int b() { return 0; }\n", app: kept(target(plain, "cc_library"), "cc_library")},
					remove:  []string{"p/c/main.cc"},
					want:    files{app: kept(target(plain, "cc_library"), "cc_library") + generated},
					notices: []string{shared("//p/c", "cc_library", plain, "//p:defs.bzl")},
				},
				{
					write: files{"p/BUILD.bazel": mapKind("cc_binary", "cc_binary", "//p:defs.bzl"), "p/c/main.cc": program, app: kept(rules, "cc_library")},
					want:  files{app: kept(strings.Replace(rules, "\"main.cc\"],\n", "\"main.cc\"],\n    deps = [\":c\"],\n", 1), "cc_library") + generated},
				},
				{
					write:   files{"p/BUILD.bazel": mapKind("cc_library", "cc_library", "//p:defs.bzl"), app: unloaded},
					remove:  []string{"p/c/main.cc"},
					want:    files{app: "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\n\n" + unloaded + generated},
					notices: []string{shared("//p/c", "cc_library", plain, "//p:defs.bzl")},
				},
				{
					write:   files{"p/BUILD.bazel": mapKind("filegroup", "filegroup", "//p:defs.bzl"), "p/defs.bzl": macro("filegroup"), app: groups},
					remove:  []string{"p/c/a.cc", "p/c/b.cc"},
					want:    files{app: groups},
					notices: []string{"//p/c:second: the built-in filegroup stays, because a target marked # keep uses it; to use filegroup from //p:defs.bzl, load it through a macro with its own name"},
				},
			},
		},
		{
			name: "a dead load where no mapping applies",
			steps: []step{{
				write:  files{"p/BUILD.bazel": "", app: "load(\"//p/c:gone.bzl\", \"mine\")\n\nmine(name = \"own\")\n"},
				remove: []string{"p/c/a.cc"},
				want:   files{app: "load(\"//p/c:gone.bzl\", \"mine\")\n\nmine(name = \"own\")\n"},
			}},
		},
		{
			name: "a chain of mappings in one file",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": "# gazelle:map_kind cc_library mid //p:defs.bzl\n" + mapKind("mid", "lax", "//p:defs.bzl"),
					"p/c/defs.bzl":  macro("laxer"),
					app:             mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p:defs.bzl", "lax"),
				},
				want: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + target("//p/c:defs.bzl", "laxer")},
			}},
		},
		{
			name: "a chain of mappings and no sources left",
			steps: []step{{
				write: files{
					"p/BUILD.bazel": "# gazelle:map_kind cc_library mid //p:defs.bzl\n" + mapKind("mid", "lax", "//p:defs.bzl"),
					app:             "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"own\",\n    srcs = [\"a.cc\"],\n)\n",
				},
				remove: []string{"p/c/a.cc"},
				want:   files{app: ""},
			}},
		},
		{
			name: "file groups above a folder without a BUILD file",
			steps: []step{
				{
					write: files{
						"BUILD.bazel":   "# gazelle:lang dx_dispatch,ownership,zig\n" + mapKind("yaml_library", "lax", "//p:defs.bzl"),
						"p/BUILD.bazel": "",
						"p/defs.bzl":    strings.NewReplacer("//cc:", "//core:", "cc_library", "yaml_library").Replace(macro("lax") + macro("laxer")),
						"p/c/a.yml":     "a: 1\n",
						"p/c/sub/x.txt": "",
						app:             mapKind("yaml_library", "laxer", "//p:defs.bzl") + yamlFiles("lax"),
					},
					want: files{app: mapKind("yaml_library", "laxer", "//p:defs.bzl") + yamlFiles("laxer")},
				},
				{
					write: files{
						app:                  yamlFiles("lax"),
						"p/c/deep/b.yml":     "b: 1\n",
						"p/c/deep/sub/x.txt": "",
						deep:                 mapKind("yaml_library", "laxer", "//p:defs.bzl") + "load(\"//p:defs.bzl\", \"lax\")\n\n# keep\nlax(\n    name = \"kept\",\n    srcs = [\"b.yml\"],\n)\n",
					},
					want: files{app: yamlFiles("lax")},
				},
			},
		},
		{
			name: "rules of another project become the macro",
			steps: []step{
				{
					write: files{
						"BUILD.bazel":   "# gazelle:lang dx_dispatch,go\n" + mapKind("go_test", "lax", "//p:defs.bzl"),
						"go.mod":        "module example.com/top\n\ngo 1.24\n",
						"p/BUILD.bazel": "",
						"p/defs.bzl":    strings.NewReplacer("//cc:", "//go:", "cc_library", "go_test").Replace(macro("lax")),
						"p/c/a_test.go": "package c\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n",
						app:             goTest("@rules_go//go:def.bzl", "go_test"),
					},
					want: files{app: "load(\"@rules_go//go:def.bzl\", \"go_test\")\n" + goTest("//p:defs.bzl", "lax")},
				},
				{
					write: files{
						"BUILD.bazel": "# gazelle:lang dx_dispatch,go\n# gazelle:map_kind go_test mid //p:defs.bzl\n" + mapKind("mid", "lax", "//p:defs.bzl"),
						app:           goTest("@rules_go//go:def.bzl", "go_test"),
					},
					want: files{app: "load(\"@rules_go//go:def.bzl\", \"go_test\")\n" + goTest("//p:defs.bzl", "lax")},
				},
			},
		},
		{
			name: "a dependency on a kept target of the outer macro",
			steps: []step{
				{
					write: files{
						"p/c/defs.bzl":    macro("laxer"),
						"p/c/a.h":         "",
						app:               mapKind("cc_library", "laxer", "//p/c:defs.bzl") + keptHeader,
						"p/d/d.cc":        "#include \"p/c/a.h\"\n",
						"p/d/BUILD.bazel": "",
					},
					remove: []string{"p/c/a.cc"},
					want: files{
						app:               mapKind("cc_library", "laxer", "//p/c:defs.bzl") + keptHeader,
						"p/d/BUILD.bazel": "load(\"//p:defs.bzl\", \"lax\")\n\nlax(\n    name = \"d\",\n    srcs = [\"d.cc\"],\n    visibility = [\"//visibility:public\"],\n    deps = [\"//p/c:own\"],\n)\n",
					},
				},
				{
					write: files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(keptHeader, "\n", "\nload(\"//p/c:defs.bzl\", \"laxer\")\n", 1) + "\nlaxer(\n    name = \"stale\",\n    srcs = [\"gone.cc\"],\n)\n"},
					want:  files{app: mapKind("cc_library", "laxer", "//p/c:defs.bzl") + strings.Replace(keptHeader, "\n", "\nload(\"//p/c:defs.bzl\", \"laxer\")\n", 1) + "\nlaxer(\n    name = \"stale\",\n    srcs = [\"gone.cc\"],\n)\n"},
				},
			},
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
		{
			name: "no mapping, a missing source beside a rule of another project",
			steps: []step{{
				write: files{"u/z.cc": "", "u/z_test.cc": program, "u/BUILD.bazel": foreign},
				want:  files{"u/BUILD.bazel": foreign},
			}},
		},
		{
			name: "no mapping, a kept rule loaded from the wrong file",
			steps: []step{{
				write: files{"u/a.cc": "", "u/BUILD.bazel": "load(\"@rules_dx//python:defs.bzl\", \"cc_library\")\n\n" + unloaded},
				want:  files{"u/BUILD.bazel": "load(\"" + plain + "\", \"cc_library\")\n\n" + unloaded},
			}},
		},
		{
			name: "no mapping, a kept rule loaded from the wrong file below a nested lockfile",
			steps: []step{{
				write: files{
					"BUILD.bazel":        "# gazelle:lang dx_dispatch,javascript\n",
					"web/package.json":   "{\"name\": \"web\"}\n",
					"web/pnpm-lock.yaml": "lockfileVersion: '9.0'\n",
					"web/BUILD.bazel":    "load(\"@rules_dx//python:defs.bzl\", \"javascript_library\")\n\n# keep\njavascript_library(\n    name = \"own\",\n    srcs = [\"a.js\"],\n)\n",
					"web/a.js":           "export const a = 1;\n",
				},
				want: files{"web/BUILD.bazel": "load(\"@npm//:defs.bzl\", \"npm_link_all_packages\")\nload(\"@rules_dx//javascript:defs.bzl\", \"javascript_library\")\n\n# keep\njavascript_library(\n    name = \"own\",\n    srcs = [\"a.js\"],\n)\n\nnpm_link_all_packages(name = \"node_modules\")\n"},
			}},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			root := t.TempDir()
			treetest.Write(t, root, base)
			for i, step := range tc.steps {
				treetest.Write(t, root, step.write)
				for _, name := range step.remove {
					if removeErr := os.Remove(filepath.Join(root, name)); removeErr != nil {
						t.Fatal(removeErr)
					}
				}
				before := buildFiles(t, root)
				manifest := runGazelle(t, gazelle, root)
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
				if again := runGazelle(t, gazelle, root); len(again.Files) > 0 || !maps.Equal(buildFiles(t, root), after) {
					t.Errorf("step %d: a second run changes %+v", i, again.Files)
				}
			}
		})
	}
}

func TestNewFilesLeaveTheNamesOfAMappedMacro(t *testing.T) {
	gazelle, err := runfiles.Rlocation(os.Getenv("GAZELLE_BINARY"))
	if err != nil {
		t.Fatal(err)
	}
	type files = map[string]string
	const (
		ccLoad   = "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\", \"cc_test\")\n\n"
		legacy   = "def legacy_cc_library(name, **kwargs):\n    cc_library(name = name, **kwargs)\n"
		macro    = ccLoad + legacy + "    cc_test(name = name + \"_smoke\")\n"
		library  = "load(\"//legacy:defs.bzl\", \"legacy_cc_library\")\n\nlegacy_cc_library(\n    name = \"parser\",\n    srcs = [\"parser.cc\"],\n    visibility = [\"//visibility:public\"],\n)\n"
		mapped   = "# gazelle:lang dx_dispatch,cc,python\n# gazelle:map_kind cc_library legacy_cc_library //legacy:defs.bzl\n"
		program  = "int main() { return 0; }\n"
		existing = `existing legacy_cc_library "parser" in parser/BUILD.bazel also declares that name; rename or delete it to get the target, or change the name in the macro`
		noSmoke  = `parser/parser_smoke.py gets no python_library "parser_smoke": ` + existing
		sameName = "load(\"//legacy:defs.bzl\", \"cc_library\")\n\ncc_library(\n    name = \"parser\",\n    srcs = [\"parser.cc\"],\n    visibility = [\"//visibility:public\"],\n)\n"
		held     = "filegroup(name = \"parser_smoke\")\n"
		goTest   = "load(\"@rules_dx//go:defs.bzl\", \"go_test\")\n\ngo_test(\n    name = \"parser_test\",\n    srcs = [\"a_test.go\"],\n)\n"
	)
	base := files{"MODULE.bazel": "", "BUILD.bazel": mapped, "legacy/BUILD.bazel": "", "legacy/defs.bzl": macro, "parser/parser.cc": "int parse() { return 0; }\n"}
	for _, tc := range []struct {
		name, dir string
		write     files
		want      string
		notices   []string
		failure   string
	}{
		{name: "a program", write: files{"parser/BUILD.bazel": library, "parser/parser_smoke.cc": program}, want: library, notices: []string{`parser/parser_smoke.cc gets no cc_binary "parser_smoke": ` + existing}},
		{name: "a library of another language", write: files{"parser/BUILD.bazel": library, "parser/parser_smoke.py": "X = 1\n"}, want: library, notices: []string{noSmoke}},
		{name: "a new call", write: files{"parser/BUILD.bazel": "", "parser/parser_smoke.cc": program}, want: library, notices: []string{`parser/parser_smoke.cc gets no cc_binary "parser_smoke": generated legacy_cc_library "parser" also declares that name; rename one of the files, or change the name in the macro`}},
		{
			name:  "a library that another folder imports",
			write: files{"parser/BUILD.bazel": library, "parser/parser_smoke.py": "X = 1\n", "app/use.py": "from parser.parser_smoke import X\n"},
			want:  library, notices: []string{noSmoke}, failure: "unresolved import \"parser\"",
		},
		{
			name: "a macro with the name of the rule",
			write: files{
				"BUILD.bazel":            strings.Replace(mapped, "legacy_cc_library", "cc_library", 1),
				"legacy/defs.bzl":        "load(\"@rules_dx//cc:defs.bzl\", \"cc_test\", _cc_library = \"cc_library\")\n\ndef cc_library(name, **kwargs):\n    _cc_library(name = name, **kwargs)\n    cc_test(name = name + \"_smoke\")\n",
				"parser/BUILD.bazel":     strings.Replace(sameName, "//legacy:defs.bzl", "@rules_dx//cc:defs.bzl", 1),
				"parser/parser_smoke.cc": program,
			},
			want: sameName, notices: []string{`parser/parser_smoke.cc gets no cc_binary "parser_smoke": ` + strings.Replace(existing, "legacy_cc_library", "cc_library", 1)},
		},
		{
			name: "a crate that another crate depends on",
			write: files{
				"BUILD.bazel":        "# gazelle:lang dx_dispatch,rust\n# gazelle:map_kind rust_library crate //legacy:defs.bzl\n",
				"legacy/defs.bzl":    "load(\"@rules_dx//rust:defs.bzl\", \"rust_library\", \"rust_test\")\n\ndef crate(name, **kwargs):\n    rust_library(name = name, **kwargs)\n    rust_test(name = name + \"_smoke\")\n",
				"parser/BUILD.bazel": held, "parser/Cargo.toml": "[package]\nname = \"parser\"\nedition = \"2021\"\n", "parser/src/lib.rs": "pub fn parse() {}\n",
				"app/Cargo.toml": "[package]\nname = \"app\"\nedition = \"2021\"\n\n[dependencies]\nparser = { path = \"../parser\" }\n", "app/src/lib.rs": "pub fn run() {\n    parser::parse();\n}\n",
			},
			want: held, failure: "unresolved import \"parser\"",
			notices: []string{`parser/src/lib.rs gets no rust_library "parser": crate "parser" also declares "parser_smoke", and existing filegroup "parser_smoke" in parser/BUILD.bazel has that name; rename or delete it to get the target, or change the name in the macro`},
		},
		{
			name: "a library that a written test would embed",
			write: files{
				"BUILD.bazel": "# gazelle:lang dx_dispatch,go\n# gazelle:map_kind go_library app //legacy:defs.bzl\n", "go.mod": "module example.com/top\n\ngo 1.24\n",
				"legacy/defs.bzl":    "load(\"@rules_dx//go:defs.bzl\", \"go_library\", \"go_test\")\n\ndef app(name, **kwargs):\n    go_library(name = name, **kwargs)\n    go_test(name = name + \"_test\")\n",
				"parser/BUILD.bazel": goTest, "parser/a.go": "package parser\n", "parser/a_test.go": "package parser\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {}\n",
			},
			want: goTest,
			notices: []string{
				`parser/BUILD.bazel keeps go_test "parser_test" as it is: it needs go_library "parser", which dx does not generate`,
				`parser/a.go gets no go_library "parser": app "parser" also declares "parser_test", and existing go_test "parser_test" in parser/BUILD.bazel has that name; rename or delete it to get the target, or change the name in the macro`,
			},
		},
		{
			name: "a macro of a nested workspace that loads its own file", dir: "nested/",
			write: files{
				"legacy/more.bzl":     ccLoad + "def more(name):\n    cc_test(name = name + \"_other\")\n",
				"nested/MODULE.bazel": "", "nested/BUILD.bazel": mapped, "nested/legacy/BUILD.bazel": "",
				"nested/legacy/defs.bzl":    "load(\"@rules_dx//cc:defs.bzl\", \"cc_library\")\nload(\"//legacy:more.bzl\", \"more\")\n\n" + legacy + "    more(name = name)\n",
				"nested/legacy/more.bzl":    ccLoad + "def more(name):\n    cc_test(name = name + \"_smoke\")\n",
				"nested/parser/BUILD.bazel": library, "nested/parser/parser.cc": "int parse() { return 0; }\n", "nested/parser/parser_smoke.cc": program,
			},
			want:    library,
			notices: []string{`nested/parser/parser_smoke.cc gets no cc_binary "parser_smoke": existing legacy_cc_library "parser" in nested/parser/BUILD.bazel also declares that name; rename or delete it to get the target, or change the name in the macro`},
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Parallel()
			root := t.TempDir()
			treetest.Write(t, root, base)
			treetest.Write(t, root, tc.write)
			for run := range 2 {
				manifest := runGazelle(t, gazelle, root)
				if failed := len(manifest.Errors) > 0; failed != (tc.failure != "") || failed && !strings.Contains(manifest.Errors[0].Message, tc.failure) {
					t.Fatalf("run %d: errors = %+v, want %q", run, manifest.Errors, tc.failure)
				}
				if got := buildFiles(t, root)[tc.dir+"parser/BUILD.bazel"]; got != tc.want {
					t.Errorf("run %d: BUILD.bazel = \n%s\nwant\n%s", run, got, tc.want)
				}
				var notices []string
				for _, taken := range manifest.NamesTaken {
					notices = append(notices, taken.Message)
				}
				if run == 0 && !slices.Equal(notices, tc.notices) || len(notices) != len(tc.notices) {
					t.Errorf("run %d: notices = %q, want %q", run, notices, tc.notices)
				}
				if run > 0 && len(manifest.Files) > 0 {
					t.Errorf("a second run changes %+v", manifest.Files)
				}
			}
		})
	}
}
