package php

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestPathsBesideCode(t *testing.T) {
	cases := []struct {
		name, code string
		want       []string
	}{
		{"single quotes", `__DIR__ . '/a.txt'`, []string{"a.txt"}},
		{"double quotes", `__DIR__ . "/a.txt"`, []string{"a.txt"}},
		{"joined literals", `__DIR__ . '/a' . '.txt'`, []string{"a.txt"}},
		{"parent folder", `__DIR__ . '/../b/a.txt'`, []string{"../b/a.txt"}},
		{"dirname", `dirname(__DIR__) . '/a.txt'`, []string{"../a.txt"}},
		{"qualified dirname with parentheses", `(\dirname(__DIR__)) . '/a.txt'`, []string{"../a.txt"}},
		{"nested dirname", `dirname(dirname(__DIR__)) . '/a.txt'`, []string{"../../a.txt"}},
		{"dirname with levels", `dirname(__DIR__, 3) . '/a.txt'`, []string{"../../../a.txt"}},
		{"dirname with computed levels", `dirname(__DIR__, $n) . '/a.txt'`, nil},
		{"variable at the end", `__DIR__ . '/a.txt' . $suffix`, nil},
		{"variable after parentheses", `(__DIR__ . '/a.txt') . $suffix`, nil},
		{"variable in the middle", `__DIR__ . '/a' . $n . '.txt'`, nil},
		{"variable in the text", `__DIR__ . "/$n.txt"`, nil},
		{"escape in the text", `__DIR__ . "/a\x20.txt"`, nil},
		{"no slash after the folder", `__DIR__ . 'a.txt'`, nil},
		{"folder alone", `__DIR__`, nil},
		{"another function", `trim(__DIR__) . '/a.txt'`, nil},
		{"path in an argument of a joined call", `'x' . f(__DIR__ . '/a.txt')`, []string{"a.txt"}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := pathsBesideCode([]byte("<?php\nclass A { function f($n) { return " + tc.code + "; } }\n")); !slices.Equal(got, tc.want) {
				t.Errorf("paths = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestDataFollowsTheFilesTheCodeReads(t *testing.T) {
	const code = "<?php\nclass Demo { const A = [__DIR__ . '/a.txt', __DIR__ . '/b.txt', __DIR__ . '/c/c.txt', __DIR__ . '/Demo.php']; }\n"
	const load = "load(\"@rules_dx//php:defs.bzl\", \"php_library\")\n\n"
	library := func(data string) string {
		return "php_library(\n    name = \"demo\",\n    srcs = [\"Demo.php\"],\n" + data + "    visibility = [\"//visibility:public\"],\n)\n"
	}
	const both = "    data = [\n        \"a.txt\",\n        \"c/c.txt\",\n    ],\n"
	const skipped = "pkg/demo/c/c.txt is not in the data of //pkg/demo, which reads it: it is in another package; add a target that lists it to data"
	cases := []struct {
		name, build, want string
		files             map[string]string
		skipped           []string
	}{
		{"new library without the file Git ignores", "", library(both), map[string]string{".gitignore": "b.txt\n", "a.txt": "", "b.txt": "", "c/c.txt": ""}, nil},
		{"entries that are gone or in another package", load + library(both), load + library(""), map[string]string{"c/c.txt": "", "c/BUILD.bazel": ""}, []string{skipped}},
		{"target of another package that lists the file", load + library("    data = [\"//pkg/demo/c\"],\n"), load + library("    data = [\"//pkg/demo/c\"],\n"), map[string]string{"c/c.txt": "", "c/BUILD.bazel": "filegroup(\n    name = \"c\",\n    srcs = [\"c.txt\"],\n)\n"}, nil},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			tc.files["Demo.php"] = code
			fixture.Rerun(t, NewLanguage, tc.build, fixture.Step{Write: tc.files, Resolved: tc.want})
			var got []string
			for _, notice := range common.TakeSkippedFiles() {
				got = append(got, notice.Message)
			}
			if got = slices.Compact(got); !slices.Equal(got, tc.skipped) {
				t.Errorf("skipped files = %q, want %q", got, tc.skipped)
			}
		})
	}
}
