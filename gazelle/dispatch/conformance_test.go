package dispatch

import (
	"cmp"
	"context"
	"flag"
	"fmt"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/bazelbuild/rules_go/go/runfiles"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

type conformanceRow struct {
	rel     string
	files   map[string]string
	kind    string
	target  string
	defs    string
	inert   []string
	oldSrcs []string
	oldKind string
	oldName string

	ownImports      bool
	skipsUnreadable bool
}

const webScript = "export const x = 1;\n"

var conformanceRows = map[string]conformanceRow{
	"ansible": {
		files: map[string]string{"site.yml": "- hosts: all\n  tasks: []\n"},
		kind:  "ansible_library", target: "ansible", defs: "ansible:defs.bzl",
		oldSrcs: []string{"old.yml"}, skipsUnreadable: true,
	},
	"astro": {
		files: map[string]string{"demo.astro": "---\nconst title = \"hello\";\n---\n\n<script>\n" + webScript + "</script>\n\n<div class=\"hello\">hello</div>\n"},
		kind:  "astro_library", target: "demo", defs: "astro:defs.bzl",
	},
	"cc": {
		files: map[string]string{"demo.cc": "#include <string>\n"},
		kind:  "cc_library", target: "demo", defs: "cc:defs.bzl",
		oldSrcs: []string{"old.cc"},
	},
	"csharp": {
		files: map[string]string{"Demo.cs": "namespace Demo;\n\nclass Demo\n"},
		kind:  "csharp_library", target: "demo", defs: "@rules_dx//csharp:defs.bzl",
		oldSrcs: []string{"Old.cs"},
	},
	"d": {
		files: map[string]string{"demo.d": "module demo;\n"},
		inert: []string{"notes.txt"},
		kind:  "d_library", target: "demo", defs: "d:defs.bzl",
		oldSrcs: []string{"old.d"},
	},
	"dart": {
		rel: "pkg/demo",
		files: map[string]string{
			"pubspec.yaml":  "name: demo\n",
			"lib/demo.dart": "int answer() => 42;\n",
		},
		kind: "dart_library", target: "demo", defs: "dart:defs.bzl",
	},
	"elixir": {
		files: map[string]string{
			"mix.exs":     "defmodule Demo.MixProject do\n  def project, do: [app: :demo, version: \"1.0.0\"]\nend\n",
			"lib/demo.ex": "defmodule Demo do\n  def f, do: true\nend\n",
		},
		kind: "elixir_app", target: "demo", defs: "elixir:defs.bzl",
		oldSrcs: []string{"lib/old.ex"},
	},
	"erlang": {
		files: map[string]string{
			"src/demo.app.src": "{application, demo, [{vsn, \"1.0.0\"}]}.\n",
			"src/demo.erl":     "-module(demo).\n-export([f/0]).\nf() -> true.\n",
		},
		kind: "erlang_app", target: "demo", defs: "erlang:defs.bzl",
		oldSrcs: []string{"src/old.erl"},
	},
	"fsharp": {
		files: map[string]string{"Demo.fs": "namespace Demo\n\ntype Demo = class end\n"},
		kind:  "fsharp_library", target: "demo", defs: "@rules_dx//fsharp:defs.bzl",
		oldSrcs: []string{"Old.fs"},
	},
	"go": {
		files: map[string]string{"demo.go": "package demo\n"},
		inert: []string{"notes.txt"},
		kind:  "go_library", target: "demo", defs: "go:defs.bzl",
		oldSrcs: []string{"old.go"},
	},
	"haskell": {
		files: map[string]string{"Demo.hs": "module Demo where\n\nimport Data.List (sort)\n"},
		kind:  "haskell_library", target: "demo", defs: "haskell:defs.bzl",
		oldSrcs: []string{"Old.hs"},
	},
	"java": {
		files: map[string]string{"Demo.java": "package demo;\n\npublic class Demo {}\n"},
		kind:  "java_library", target: "demo", defs: "java:defs.bzl",
		oldSrcs: []string{"Old.java"},
	},
	"javascript": {
		files: map[string]string{"demo.js": "export const x = 1;\n"},
		kind:  "javascript_library", target: "demo", defs: "javascript:defs.bzl",
		inert: []string{"notes.txt", "widget.d.ts"},
	},
	"julia": {
		files: map[string]string{
			"Project.toml": "name = \"Demo\"\nuuid = \"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa\"\n",
			"src/Demo.jl":  "module Demo\nend\n",
		},
		kind: "julia_library", target: "Demo", defs: "julia:defs.bzl",
		oldSrcs: []string{"src/Old.jl"},
	},
	"kotlin": {
		files: map[string]string{"Demo.kt": "package demo\n\nclass Demo\n"},
		kind:  "kotlin_library", target: "demo", defs: "kotlin:defs.bzl",
		oldSrcs: []string{"Old.kt"},
	},
	"lua": {
		files: map[string]string{"demo.lua": "return {}\n"},
		kind:  "lua_library", target: "demo", defs: "lua:defs.bzl",
		oldSrcs: []string{"old.lua"},
		inert:   []string{"demo.txt"},
	},
	"mdx": {
		files: map[string]string{"demo.mdx": webScript + "\n# Demo\n\nContent.\n"},
		kind:  "mdx_library", target: "demo", defs: "mdx:defs.bzl",
	},
	"ownership": {
		files: map[string]string{"Dockerfile": "FROM scratch\n", "CMakeLists.txt": "project(demo)\n", "main.bicep": "targetScope = 'subscription'\n", "guide.adoc": "= Guide\n"},
		kind:  "dockerfile_library", target: "dockerfile", defs: "dockerfile:defs.bzl",
		oldKind: "sql_library", oldName: "sql", skipsUnreadable: true,
	},
	"perl": {
		files: map[string]string{"Demo.pm": "package Demo;\n1;\n"},
		kind:  "perl_library", target: "demo", defs: "perl:defs.bzl",
		oldSrcs: []string{"Old.pm"},
		inert:   []string{"notes.txt"},
	},
	"php": {
		files: map[string]string{"Demo.php": "<?php\nclass Demo {}\n"},
		kind:  "php_library", target: "demo", defs: "php:defs.bzl",
		oldSrcs: []string{"Old.php"},
		inert:   []string{"bin/x.php"},
	},
	"powershell": {
		files: map[string]string{"Demo.psm1": "function Get-Greeting { 'hi' }\n"},
		kind:  "powershell_library", target: "demo", defs: "powershell:defs.bzl",
		oldSrcs: []string{"Old.psm1"},
	},
	"protobuf": {
		files: map[string]string{"demo.proto": "syntax = \"proto3\";\n"},
		kind:  "protobuf_library", target: "demo_proto", defs: "protobuf:defs.bzl",
		oldSrcs: []string{"old.proto"},
	},
	"avro": {
		files: map[string]string{"demo.avdl": "protocol Demo {\n}\n"},
		kind:  "avro_library", target: "demo", defs: "avro:defs.bzl",
		oldSrcs: []string{"old.avdl"},
	},
	"capnproto": {
		files: map[string]string{"demo.capnp": "@0xdbb9ad1f14bf0b36;\n"},
		kind:  "capnproto_library", target: "demo", defs: "capnproto:defs.bzl",
		oldSrcs: []string{"old.capnp"},
	},
	"flatbuffers": {
		files: map[string]string{"demo.fbs": "table Demo {}\n"},
		kind:  "flatbuffers_library", target: "demo", defs: "flatbuffers:defs.bzl",
		oldSrcs: []string{"old.fbs"},
	},
	"fortran": {
		files: map[string]string{"demo.f90": "module demo\nend module demo\n"},
		kind:  "fortran_library", target: "demo", defs: "fortran:defs.bzl",
		oldSrcs: []string{"old.f90"},
	},
	"thrift": {
		files: map[string]string{"demo.thrift": "struct Demo {}\n"},
		kind:  "thrift_library", target: "demo", defs: "thrift:defs.bzl",
		oldSrcs: []string{"old.thrift"},
	},
	"python": {
		files: map[string]string{"demo.py": "x = 1\n"},
		kind:  "python_library", target: "demo", defs: "python:defs.bzl",
		oldSrcs: []string{"old.py"},
		inert:   []string{"notes.txt", "orphan.pyi"},
	},
	"rego": {
		files: map[string]string{"demo.rego": "package demo\n"},
		kind:  "rego_library", target: "demo", defs: "rego:defs.bzl",
		oldSrcs: []string{"old.rego"},
	},
	"ruby": {
		files: map[string]string{"demo.rb": "module Demo\nend\n"},
		kind:  "ruby_library", target: "demo", defs: "ruby:defs.bzl",
		oldSrcs: []string{"old.rb"},
	},
	"rust": {
		rel:   "crates/demo",
		files: map[string]string{"src/lib.rs": "pub fn demo() {}\n"},
		kind:  "rust_library", target: "demo", defs: "rust:defs.bzl",
		ownImports: true,
	},
	"scala": {
		files: map[string]string{"Demo.scala": "package demo\n\nclass Demo\n"},
		kind:  "scala_library", target: "demo", defs: "scala:defs.bzl",
		oldSrcs: []string{"Old.scala"},
	},
	"svelte": {
		files: map[string]string{"demo.svelte": "<script>\n" + webScript + "</script>\n\n<div>hello</div>\n"},
		kind:  "svelte_library", target: "demo", defs: "svelte:defs.bzl",
	},
	"ocaml": {
		files: map[string]string{"demo.ml": "let x = 1\n"},
		kind:  "ocaml_module", target: "demo", defs: "ocaml:defs.bzl",
		skipsUnreadable: true,
	},
	"swift": {
		files: map[string]string{"Demo.swift": "import Foundation\n"},
		kind:  "swift_library", target: "demo", defs: "swift:defs.bzl",
		oldSrcs: []string{"Old.swift"},
	},
	"typescript": {
		files: map[string]string{"demo.ts": "export const x = 1;\n", "tsconfig.json": "{}\n"},
		kind:  "typescript_library", target: "demo", defs: "typescript:defs.bzl",
		inert: []string{"notes.txt", "widget.d.ts", "orphan.d.mts"},
	},
	"vue": {
		files: map[string]string{"demo.vue": "<template>\n  <div>hello</div>\n</template>\n\n<script>\nexport default {};\n</script>\n"},
		kind:  "vue_library", target: "demo", defs: "vue:defs.bzl",
	},
	"zig": {
		files: map[string]string{"demo.zig": "const std = @import(\"std\");\n"},
		kind:  "zig_library", target: "demo", defs: "zig:defs.bzl",
		oldSrcs: []string{"old.zig"},
	},
}

func (r conformanceRow) relPath() string {
	if r.rel == "" {
		return "pkg/demo"
	}
	return r.rel
}

func (r conformanceRow) staleRule() (kind, name string) {
	kind, name = r.oldKind, r.oldName
	if kind == "" {
		kind = r.kind
	}
	if name == "" {
		name = "old"
	}
	return kind, name
}

func (r conformanceRow) inertFiles() []string {
	if r.inert == nil {
		return []string{"notes.txt"}
	}
	return r.inert
}

func composedByName() map[string]func() language.Language {
	out := map[string]func() language.Language{}
	for i, lang := range composedLanguages() {
		out[lang.Name()] = func() language.Language { return composedLanguages()[i] }
	}
	return out
}

func TestConformanceRowsMatchComposedLanguages(t *testing.T) {
	composed := composedByName()
	for _, name := range slices.Sorted(mapKeys(composed)) {
		if _, ok := conformanceRows[name]; !ok {
			t.Errorf("%s is composed into dispatch but has no conformance row", name)
		}
	}
	for _, name := range slices.Sorted(mapKeys(conformanceRows)) {
		if _, ok := composed[name]; !ok {
			t.Errorf("%s has a conformance row but is not composed into dispatch", name)
		}
	}
}

func TestGazelleLanguagePackagesAreRegistered(t *testing.T) {
	listing, err := runfiles.Rlocation(os.Getenv("GAZELLE_SUBPACKAGES"))
	if err != nil {
		t.Fatal(err)
	}
	subpackages, err := os.ReadFile(listing)
	if err != nil {
		t.Fatal(err)
	}
	registered := map[string]bool{}
	for _, name := range registeredPackages {
		registered[name] = true
	}
	for _, name := range supportPackages {
		registered[name] = true
	}
	found := map[string]bool{}
	for name := range strings.FieldsSeq(string(subpackages)) {
		found[name] = true
		if !registered[name] {
			t.Errorf("gazelle/%s is not in GAZELLE_LANGUAGES or GAZELLE_SUPPORT_PACKAGES in gazelle/languages.bzl", name)
		}
	}
	for _, name := range registeredPackages {
		if !found[name] {
			t.Errorf("GAZELLE_LANGUAGES lists %s but gazelle/%s does not exist", name, name)
		}
		if _, ok := conformanceRows[name]; !ok {
			t.Errorf("GAZELLE_LANGUAGES lists %s but conformanceRows has no row", name)
		}
	}
}

func mapKeys[V any](m map[string]V) func(func(string) bool) {
	return func(yield func(string) bool) {
		for key := range m {
			if !yield(key) {
				return
			}
		}
	}
}

func TestLanguageConformance(t *testing.T) {
	composed := composedByName()
	empty := t.TempDir()
	for _, name := range slices.Sorted(mapKeys(conformanceRows)) {
		newLang, ok := composed[name]
		if !ok {
			continue
		}
		row := conformanceRows[name]
		t.Run(name, func(t *testing.T) {
			tree := writeRowFiles(t, row, row.files)
			t.Run("metadata", func(t *testing.T) { checkMetadata(t, name, row, newLang(), empty) })
			t.Run("inert", func(t *testing.T) { checkInert(t, row, newLang()) })
			t.Run("stale", func(t *testing.T) { checkStaleSweep(t, row, newLang(), tree) })
			t.Run("after_error", func(t *testing.T) { checkAfterError(t, row, newLang(), tree) })
			t.Run("deleted", func(t *testing.T) { checkDeletedSources(t, row, newLang) })
			t.Run("changed", func(t *testing.T) { checkChangedRules(t, row, newLang) })
			t.Run("kind_mismatch", func(t *testing.T) { checkKindMismatch(t, name, row, newLang(), tree) })
			t.Run("ignore_naming", func(t *testing.T) { checkIgnoreNaming(t, name, newLang(), empty) })
			t.Run("stale_ignore", func(t *testing.T) { checkStaleIgnore(t, name, row, newLang(), tree) })
			if !row.ownImports {
				t.Run("resolve", func(t *testing.T) { checkResolve(t, name, row, newLang, empty) })
			}
		})
	}
}

func lifecycle(t *testing.T, lang language.Language) language.LifecycleManager {
	t.Helper()
	lm, ok := lang.(language.LifecycleManager)
	if !ok {
		t.Fatalf("%s does not implement language.LifecycleManager", lang.Name())
	}
	return lm
}

func freshConfig(root string) *config.Config {
	c := config.New()
	c.RepoRoot = root
	return c
}

func checkMetadata(t *testing.T, name string, row conformanceRow, lang language.Language, empty string) {
	if lang.Name() != name {
		t.Errorf("Name() = %q, want %q", lang.Name(), name)
	}
	if _, ok := lang.Kinds()[row.kind]; !ok {
		t.Errorf("Kinds() = %v, want %s among them", lang.Kinds(), row.kind)
	}
	if !slices.Contains(lang.KnownDirectives(), "dx_ignore_import") {
		t.Errorf("KnownDirectives() = %v, want dx_ignore_import", lang.KnownDirectives())
	}
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	c := freshConfig(empty)
	lang.RegisterFlags(flag.NewFlagSet(name, flag.ContinueOnError), "update", c)
	if err := lang.CheckFlags(flag.NewFlagSet(name, flag.ContinueOnError), c); err != nil {
		t.Errorf("CheckFlags() = %v, want nil", err)
	}
	lang.Configure(c, "pkg", nil)
	if done, ok := lang.(language.FinishableLanguage); ok {
		done.DoneGeneratingRules()
	}
	if got := lang.Embeds(nil, label.NoLabel); got != nil {
		t.Errorf("Embeds() = %v, want nil", got)
	}
	lm.AfterResolvingDeps(context.Background())
	if got := common.Errors.Take(); got != nil {
		t.Errorf("Configure without a BUILD file recorded %#v, want none", got)
	}
	loads := lang.Loads()
	defsLabel := "@rules_dx//" + row.defs
	if strings.HasPrefix(row.defs, "@") {
		defsLabel = row.defs
	}
	loadsKind := false
	for _, load := range loads {
		if load.Name == defsLabel && slices.Contains(load.Symbols, row.kind) {
			loadsKind = true
		}
	}
	if !loadsKind {
		t.Errorf("Loads() = %+v, want %s loaded from %s", loads, row.kind, defsLabel)
	}
	aware, ok := lang.(language.ModuleAwareLanguage)
	if !ok {
		t.Fatalf("%s does not implement language.ModuleAwareLanguage", name)
	}
	if got := aware.ApparentLoads(func(string) string { return "" }); !reflect.DeepEqual(got, loads) {
		t.Errorf("ApparentLoads(identity) = %+v, want Loads() %+v", got, loads)
	}
	renamed := aware.ApparentLoads(func(module string) string {
		if module == "rules_dx" {
			return "renamed_dx"
		}
		return ""
	})
	wantRenamed := make([]rule.LoadInfo, len(loads))
	for i, load := range loads {
		wantRenamed[i] = load
		if rest, restOK := strings.CutPrefix(load.Name, "@rules_dx//"); restOK {
			wantRenamed[i].Name = "@renamed_dx//" + rest
		}
	}
	if !reflect.DeepEqual(renamed, wantRenamed) {
		t.Errorf("ApparentLoads(renamed_dx) = %+v, want %+v", renamed, wantRenamed)
	}
}

type rowTree struct {
	root, dir        string
	regular, subdirs []string
}

func writeRowFiles(t *testing.T, row conformanceRow, files map[string]string) rowTree {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(row.relPath()))
	if err := os.MkdirAll(dir, 0o755); err != nil {
		t.Fatal(err)
	}
	var regular []string
	seen := map[string]bool{}
	write := func(name, content string) {
		if first, _, nested := strings.Cut(name, "/"); nested {
			seen[first] = true
		}
		path := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
		if !strings.Contains(name, "/") {
			regular = append(regular, name)
		}
	}
	for name, content := range files {
		write(name, content)
	}
	for _, name := range row.inertFiles() {
		write(name, "not a source\n")
	}
	sort.Strings(regular)
	return rowTree{root: root, dir: dir, regular: regular, subdirs: slices.Sorted(mapKeys(seen))}
}

func generateRow(t *testing.T, lang language.Language, row conformanceRow, tree rowTree, f *rule.File) language.GenerateResult {
	t.Helper()
	c := freshConfig(tree.root)
	lang.Configure(c, row.relPath(), f)
	args := language.GenerateArgs{
		Config:       c,
		Dir:          tree.dir,
		Rel:          row.relPath(),
		File:         f,
		RegularFiles: tree.regular,
		Subdirs:      tree.subdirs,
	}
	result := lang.GenerateRules(args)
	fixture.CheckUnedited(t, lang, args, result.Gen)
	return result
}

func staleFile(row conformanceRow, directives ...rule.Directive) *rule.File {
	f := rule.EmptyFile("BUILD.bazel", row.relPath())
	old := rule.NewRule(row.staleRule())
	if row.oldSrcs != nil {
		old.SetAttr("srcs", row.oldSrcs)
	}
	for _, r := range []*rule.Rule{old, rule.NewRule("filegroup", "keep"), rule.NewRule(row.kind, row.target)} {
		r.Insert(f)
	}
	f.Sync()
	f.Directives = directives
	return f
}

func checkInert(t *testing.T, row conformanceRow, lang language.Language) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	result := generateRow(t, lang, row, writeRowFiles(t, row, nil), nil)
	if len(result.Gen) != 0 || len(result.Empty) != 0 {
		t.Errorf("inert files %v generated %d rules and %d empty rules, want none", row.inertFiles(), len(result.Gen), len(result.Empty))
	}
	lm.AfterResolvingDeps(context.Background())
	if got := common.Errors.Take(); got != nil {
		t.Errorf("inert files recorded %#v, want none", got)
	}
}

func checkStaleSweep(t *testing.T, row conformanceRow, lang language.Language, tree rowTree) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	result := generateRow(t, lang, row, tree, staleFile(row))
	_, stale := row.staleRule()
	if len(result.Gen) == 0 {
		t.Errorf("generated no rules from %v", slices.Sorted(mapKeys(row.files)))
	}
	var empty []string
	for _, r := range result.Empty {
		empty = append(empty, r.Name())
	}
	if len(empty) == 0 || slices.ContainsFunc(empty, func(name string) bool { return name != stale }) {
		t.Errorf("empty rules = %v, want only %s", empty, stale)
	}
	lm.AfterResolvingDeps(context.Background())
	if got := common.Errors.Take(); got != nil {
		t.Errorf("stale sweep recorded %#v, want none", got)
	}
}

func checkAfterError(t *testing.T, row conformanceRow, lang language.Language, tree rowTree) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	bad := row
	bad.rel = "bad/demo"
	unreadable := writeRowFiles(t, bad, row.files)
	for name := range row.files {
		path := filepath.Join(unreadable.dir, filepath.FromSlash(name))
		if err := os.Remove(path); err != nil {
			t.Fatal(err)
		}
		if err := os.Symlink("gone", path); err != nil {
			t.Fatal(err)
		}
	}
	generateRow(t, lang, bad, unreadable, nil)
	result := generateRow(t, lang, row, tree, nil)
	if !slices.ContainsFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == row.kind && r.Name() == row.target }) {
		t.Errorf("a package after one with an error generated %d rules, want %s %s among them", len(result.Gen), row.kind, row.target)
	}
	lm.AfterResolvingDeps(context.Background())
	if got := common.Errors.Take(); (len(got) == 0) != row.skipsUnreadable {
		t.Errorf("the unreadable package recorded %#v, want an error: %t", got, !row.skipsUnreadable)
	}
}

func checkDeletedSources(t *testing.T, row conformanceRow, newLang func() language.Language) {
	file := fixture.Rerun(t, newLang, "",
		fixture.Step{Write: row.files, Want: map[string]string{row.target: row.kind}},
		fixture.Step{Remove: slices.Sorted(mapKeys(row.files))})
	var left []string
	for _, r := range file.Rules {
		if !slices.Equal(r.AttrStrings("srcs"), []string{"BUILD.bazel"}) {
			left = append(left, r.Name())
		}
	}
	if len(left) != 0 {
		t.Errorf("rules left without their sources = %v, want none, in\n%s", left, file.Format())
	}
}

func checkChangedRules(t *testing.T, row conformanceRow, newLang func() language.Language) {
	name := fmt.Sprintf("    name = %q,\n", row.target)
	for change, attrs := range map[string]string{"attribute": name + "    tags = [\"manual\"],\n", "comment": "    # ours\n" + name} {
		t.Run(change, func(t *testing.T) {
			want := map[string]string{row.target: row.kind}
			fixture.Rerun(t, newLang, "",
				fixture.Step{Write: row.files, Want: want},
				fixture.Step{Replace: name, New: attrs, Want: want},
				fixture.Step{Remove: slices.Sorted(mapKeys(row.files)), Want: want})
		})
	}
}

func checkKindMismatch(t *testing.T, name string, row conformanceRow, lang language.Language, tree rowTree) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	f := rule.EmptyFile("BUILD.bazel", row.relPath())
	f.Rules = append(f.Rules, rule.NewRule("filegroup", row.target))
	result := generateRow(t, lang, row, tree, f)
	for _, r := range result.Gen {
		if r.Name() == row.target {
			t.Errorf("generated %s(%s) over an existing filegroup, want it refused", r.Kind(), r.Name())
		}
	}
	lm.AfterResolvingDeps(context.Background())
	wantErrorEntry(t, name, name+": "+row.relPath()+": target name", false)
}

func ignoreDirectives(values ...string) *rule.File {
	f := rule.EmptyFile("BUILD.bazel", "app")
	for _, value := range values {
		f.Directives = append(f.Directives, rule.Directive{Key: "dx_ignore_import", Value: value})
	}
	return f
}

func checkIgnoreNaming(t *testing.T, name string, lang language.Language, empty string) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	c := freshConfig(empty)
	lang.Configure(c, "app", ignoreDirectives(name+" Dropped", name+" Second", "other Foreign", ""))
	lm.AfterResolvingDeps(context.Background())
	if got := common.Errors.Take(); got != nil {
		t.Errorf("a foreign or empty ignore recorded %#v, want none", got)
	}
	var values []string
	for _, entry := range common.InheritedIgnores(c, name) {
		values = append(values, entry.Value)
	}
	if !reflect.DeepEqual(values, []string{"Dropped", "Second"}) {
		t.Errorf("ignores = %v, want [Dropped Second]", values)
	}
	lm.Before(context.Background())
	lang.Configure(freshConfig(empty), "app", ignoreDirectives(name))
	lm.AfterResolvingDeps(context.Background())
	wantErrorEntry(t, name, name+": //app: malformed # gazelle:dx_ignore_import", false)
	lm.Before(context.Background())
	lang.Configure(freshConfig(empty), "app", ignoreDirectives(name+" "+name+" x"))
	lm.AfterResolvingDeps(context.Background())
	wantErrorEntry(t, name, name+": //app: malformed # gazelle:dx_ignore_import", false)
}

func checkStaleIgnore(t *testing.T, name string, row conformanceRow, lang language.Language, tree rowTree) {
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	f := staleFile(row, rule.Directive{Key: "dx_ignore_import", Value: name + " Unused"})
	generateRow(t, lang, row, tree, f)
	lm.AfterResolvingDeps(context.Background())
	wantErrorEntry(t, name, "stale # gazelle:dx_ignore_import", true)
}

func checkResolve(t *testing.T, name string, row conformanceRow, newLang func() language.Language, empty string) {
	unresolved := []string{name + ": //app/sub: unresolved import \"missing\"; ", "; or add \"# gazelle:dx_ignore_import " + name + " missing\" to app/sub/BUILD.bazel"}
	for _, tc := range []struct {
		name            string
		imports         []string
		mapped, ignored bool
		wantDep         bool
		wantError       []string
	}{
		{name: "no import"},
		{name: "unresolved", imports: []string{"missing"}, wantError: unresolved},
		{name: "ignored by a parent", imports: []string{"missing"}, ignored: true},
		{name: "mapped", imports: []string{"missing"}, mapped: true, wantDep: true},
		{name: "mapped and ignored", imports: []string{"missing"}, mapped: true, ignored: true, wantError: []string{name + ": //app/sub: import \"missing\" has both an exact", " and ignore"}},
	} {
		lang := newLang()
		lm := lifecycle(t, lang)
		lm.Before(context.Background())
		var mapping []rule.Directive
		if tc.mapped {
			mapping = []rule.Directive{{Key: "resolve", Value: name + " missing //mapped:dep"}}
		}
		c := fixture.ResolverConfig(t, mapping)
		c.RepoRoot = empty
		if tc.ignored {
			lang.Configure(c, "app", ignoreDirectives(name+" missing"))
			lang.GenerateRules(language.GenerateArgs{Config: c, Dir: c.RepoRoot, Rel: "app"})
		}
		c = c.Clone()
		lang.Configure(c, "app/sub", nil)
		index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
		index.Finish()
		r := rule.NewRule(row.kind, "sub")
		lang.Resolve(c, index, nil, r, common.WrapImportSet(tc.imports), label.New("", "app/sub", "sub"))
		lm.AfterResolvingDeps(context.Background())
		if got := slices.Contains(r.AttrStrings("deps"), "//mapped:dep"); got != tc.wantDep {
			t.Errorf("%s: deps = %v, want //mapped:dep there: %v", tc.name, r.AttrStrings("deps"), tc.wantDep)
		}
		got := common.Messages(common.Errors.Take())
		if tc.wantError == nil && len(got) == 0 {
			continue
		}
		if tc.wantError == nil || len(got) != 1 || !strings.HasPrefix(got[0], tc.wantError[0]) || !strings.HasSuffix(got[0], tc.wantError[1]) || len(got[0]) <= len(tc.wantError[0]+tc.wantError[1]) {
			t.Errorf("%s: errors = %q, want %q", tc.name, got, tc.wantError)
		}
	}
}

func wantErrorEntry(t *testing.T, name, want string, contains bool) {
	t.Helper()
	got := common.Errors.Take()
	for _, entry := range got {
		if entry.Language != name {
			continue
		}
		if contains && strings.Contains(entry.Message, want) || !contains && strings.HasPrefix(entry.Message, want) {
			return
		}
	}
	t.Errorf("errors = %#v, want a %s entry matching %q", got, name, want)
}

func missingImport(t *testing.T, lang language.Language, name, root string) string {
	t.Helper()
	lm := lifecycle(t, lang)
	lm.Before(context.Background())
	c := fixture.ResolverConfig(t, nil)
	c.RepoRoot = root
	lang.Configure(c, "app", nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()
	lang.Resolve(c, index, nil, rule.NewRule(conformanceRows[name].kind, "app"), common.WrapImportSet([]string{"missing"}), label.New("", "app", "app"))
	lm.AfterResolvingDeps(context.Background())
	return strings.Join(common.Messages(common.Errors.Take()), "\n")
}

func TestUnresolvedImportNamesTheLockToDeclare(t *testing.T) {
	type lockHint struct {
		ecosystem, manifest, declares string
		create, unread                bool
	}
	hints := map[string]lockHint{
		"ansible":    {ecosystem: "ansible"},
		"astro":      {ecosystem: "npm", create: true},
		"csharp":     {ecosystem: "nuget"},
		"d":          {ecosystem: "dub"},
		"dart":       {ecosystem: "pub"},
		"elixir":     {ecosystem: "hex"},
		"erlang":     {ecosystem: "hex", manifest: common.RebarConfig},
		"fortran":    {ecosystem: "fpm"},
		"fsharp":     {ecosystem: "nuget"},
		"go":         {ecosystem: "go", declares: "go.mod", create: true},
		"haskell":    {ecosystem: "cabal", unread: true},
		"java":       {ecosystem: "maven"},
		"javascript": {ecosystem: "npm", create: true},
		"julia":      {ecosystem: "julia", create: true},
		"kotlin":     {ecosystem: "maven"},
		"lua":        {ecosystem: "luarocks"},
		"mdx":        {ecosystem: "npm", create: true},
		"ocaml":      {ecosystem: "opam", unread: true},
		"perl":       {ecosystem: "cpan"},
		"php":        {ecosystem: "composer"},
		"powershell": {ecosystem: "powershell"},
		"python":     {ecosystem: "uv", create: true},
		"ruby":       {ecosystem: "ruby"},
		"scala":      {ecosystem: "maven"},
		"svelte":     {ecosystem: "npm", create: true},
		"swift":      {ecosystem: "swiftpm"},
		"typescript": {ecosystem: "npm", create: true},
		"vue":        {ecosystem: "npm", create: true},
		"zig":        {ecosystem: "zig"},
	}
	for name, newLang := range composedByName() {
		t.Run(name, func(t *testing.T) {
			lang := newLang()
			hint, listed := hints[name]
			if looksUp := slices.Contains(lang.KnownDirectives(), common.ExternalDirective); looksUp != (listed && !hint.unread) {
				t.Fatalf("looks up locks: %v, but the table has %+v", looksUp, hint)
			}
			if !listed {
				return
			}
			got := missingImport(t, lang, name, t.TempDir())
			lock := cmp.Or(hint.declares, common.LockName(hint.ecosystem))
			for text, want := range map[string]bool{
				"for a package from " + cmp.Or(hint.manifest, common.ManifestName(hint.ecosystem)) + ", ": hint.declares == "",
				"declare " + lock + " in MODULE.bazel with a ":                                            true,
				"create " + lock + ", ":   hint.create,
				"run dx generate --apply": true,
				"dx does not find modules in that lock yet, so also add a mapping": hint.unread,
				"go.sum": false,
			} {
				if strings.Contains(got, text) != want {
					t.Errorf("message has %q: %v, want %v\n%s", text, !want, want, got)
				}
			}
		})
	}
}

func TestUnresolvedImportSaysWhetherTheUnreadLockIsDeclared(t *testing.T) {
	const (
		declare  = "declare %s in MODULE.bazel"
		declared = "dx does not find modules in %s yet, so a package from it needs a mapping; add "
	)
	for _, lang := range []struct{ name, extension, lock string }{
		{"haskell", "cabal", "cabal.lock.json"},
		{"ocaml", "opam", "opam.lock.json"},
	} {
		use := fmt.Sprintf("bazel_dep(name = \"rules_dx\")\nlocks = use_extension(\"@rules_dx//%s:extensions.bzl\", %q)\n", lang.name, lang.extension)
		for _, tc := range []struct{ name, module, want, absent string }{
			{"no module file", "", declare, declared},
			{"another lock", "bazel_dep(name = \"rules_dx\")\nlocks = use_extension(\"@rules_dx//ruby:extensions.bzl\", \"ruby\")\nlocks.lock(name = \"gems\", lock = \"//:ruby.lock.json\")\n", declare, declared},
			{"declared", use + fmt.Sprintf("locks.lock(name = \"hub\", lock = \"//:%s\")\n", lang.lock), declared, declare},
			{"computed", use + "locks.lock(name = \"hub\", lock = LOCK)\n", "MODULE.bazel:3: cannot read lock of ", declare},
		} {
			t.Run(lang.name+", "+tc.name, func(t *testing.T) {
				root := t.TempDir()
				if tc.module != "" {
					fixture.Write(t, root, "MODULE.bazel", tc.module)
				}
				got := missingImport(t, composedByName()[lang.name](), lang.name, root)
				text := func(format string) string { return strings.ReplaceAll(format, "%s", lang.lock) }
				if !strings.Contains(got, text(tc.want)) || strings.Contains(got, text(tc.absent)) {
					t.Errorf("message = %s\nwant %q and not %q", got, text(tc.want), text(tc.absent))
				}
			})
		}
	}
}
