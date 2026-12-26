package dispatch

import (
	"context"
	"os"
	"path/filepath"
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/language"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func TestGenerateStopsBeforeARuleGoesWithABrokenLink(t *testing.T) {
	const missing, directory = "missing", "folder"
	refused := func(src string) []string {
		return []string{"dx_dispatch: //pkg:mine lists " + src + ", a link that leads to no file; repair the link, or delete it with the rule"}
	}
	for _, tc := range []struct {
		name, lang, build, src, target string
		want                           []string
	}{
		{"Ansible", "ansible", `ansible_library(name = "mine", srcs = ["a.yml"])`, "a.yml", missing, refused("a.yml")},
		{"C++", "cc", `cc_library(name = "mine", srcs = ["a.cc"])`, "a.cc", missing, refused("a.cc")},
		{"C++ header", "cc", `cc_library(name = "mine", hdrs = ["a.h"])`, "a.h", missing, refused("a.h")},
		{"C#", "csharp", `csharp_library(name = "mine", srcs = ["a.cs"])`, "a.cs", missing, refused("a.cs")},
		{"Dart", "dart", `dart_library(name = "mine", srcs = ["a.dart"])`, "a.dart", missing, refused("a.dart")},
		{"Fortran", "fortran", `fortran_library(name = "mine", srcs = ["a.f90"])`, "a.f90", missing, refused("a.f90")},
		{"F#", "fsharp", `fsharp_library(name = "mine", srcs = ["a.fs"])`, "a.fs", missing, refused("a.fs")},
		{"Java", "java", `java_library(name = "mine", srcs = ["A.java"])`, "A.java", missing, refused("A.java")},
		{"Kotlin", "kotlin", `kotlin_library(name = "mine", srcs = ["A.kt"])`, "A.kt", missing, refused("A.kt")},
		{"Perl", "perl", `perl_library(name = "mine", srcs = ["a.pm"])`, "a.pm", missing, refused("a.pm")},
		{"Ruby", "ruby", `ruby_library(name = "mine", srcs = ["a.rb"])`, "a.rb", missing, refused("a.rb")},
		{"Scala", "scala", `scala_library(name = "mine", srcs = ["A.scala"])`, "A.scala", missing, refused("A.scala")},
		{"Swift", "swift", `swift_library(name = "mine", srcs = ["a.swift"])`, "a.swift", missing, refused("a.swift")},
		{"link to a directory", "cc", `cc_library(name = "mine", srcs = ["a.cc"])`, "a.cc", directory, nil},
		{"deleted source", "cc", `cc_library(name = "mine", srcs = ["gone.cc"])`, "a.cc", missing, nil},
		{"kept rule", "cc", "# keep\ncc_library(name = \"mine\", srcs = [\"a.cc\"])", "a.cc", missing, nil},
		{"output of another rule", "cc", "genrule(name = \"gen\", outs = [\"a.cc\"], cmd = \"\")\ncc_library(name = \"mine\", srcs = [\"a.cc\"])", "a.cc", missing, nil},
		{"rule of another kind", "cc", `filegroup(name = "mine", srcs = ["a.cc"])`, "a.cc", missing, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			c := freshConfig(t.TempDir())
			dir := filepath.Join(c.RepoRoot, "pkg")
			if err := os.MkdirAll(filepath.Join(dir, directory), 0o755); err != nil {
				t.Fatal(err)
			}
			linktest.Link(t, tc.target, filepath.Join(dir, tc.src))
			args := language.GenerateArgs{Config: c, Dir: dir, Rel: "pkg", File: mustLoad(t, filepath.Join(dir, "BUILD.bazel"), "pkg", tc.build)}
			lang := composedByName()[tc.lang]()
			lang.Configure(c, "pkg", args.File)
			args.OtherEmpty = lang.GenerateRules(args).Empty
			l := &dispatchLang{}
			l.GenerateRules(args)
			if got := common.Messages(l.errors); !slices.Equal(got, tc.want) {
				t.Errorf("errors = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestBrokenLockIsReportedOncePerRun(t *testing.T) {
	c := freshConfig(t.TempDir())
	sources := []string{"app.js", "lib.ts"}
	packages := []string{"", "apps/api", "apps/web", "libs/core"}
	fixture.Write(t, c.RepoRoot, "tsconfig.json", "{}\n")
	for _, rel := range packages {
		fixture.Write(t, c.RepoRoot, filepath.Join(rel, "package.json"), "{}\n")
		for _, src := range sources {
			fixture.Write(t, c.RepoRoot, filepath.Join(rel, src), "export const x = 1;\n")
		}
	}
	if err := os.Mkdir(filepath.Join(c.RepoRoot, "pnpm-lock.yaml"), 0o755); err != nil {
		t.Fatal(err)
	}
	langs := append(composedLanguages(), &dispatchLang{})
	for _, lang := range langs {
		common.MustAs[language.LifecycleManager](lang).Before(context.Background())
	}
	common.CacheDirs(c)
	for _, rel := range packages {
		pkg := c
		if rel != "" {
			pkg = c.Clone()
		}
		for _, lang := range langs {
			lang.Configure(pkg, rel, nil)
		}
		for _, lang := range langs {
			lang.GenerateRules(language.GenerateArgs{Config: pkg, Dir: filepath.Join(c.RepoRoot, rel), Rel: rel, RegularFiles: append([]string{"package.json"}, sources...)})
		}
	}
	_, errOut := stubExit(t)
	for _, lang := range langs {
		common.MustAs[language.LifecycleManager](lang).AfterResolvingDeps(context.Background())
	}
	want := "Generation failed:\n//: cannot read the manifest: is a directory; make this file readable or correct it, then run Gazelle again (pnpm-lock.yaml)\n"
	if errOut.String() != want {
		t.Errorf("stderr = %q, want %q", errOut.String(), want)
	}
}
