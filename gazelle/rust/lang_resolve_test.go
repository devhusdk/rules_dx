package rust

import (
	"maps"
	"math/rand/v2"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestResolveMirrorPaths(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"lib/b", "b"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	mirrored := rule.NewRule(binaryKind, "app")
	l.Resolve(cfg, index, nil, mirrored, targetImports{mirrorPaths: []string{"b"}}, label.New("", "app", "app"))
	if got := strings.Join(mirrored.AttrStrings("deps"), ","); got != "//lib/b" {
		t.Errorf("mirrored deps = %q, want //lib/b", got)
	}
	own := rule.NewRule(libraryKind, "b")
	l.Resolve(cfg, index, nil, own, targetImports{mirrorPaths: []string{"b"}}, label.New("", "lib/b", "b"))
	if own.Attr("deps") != nil {
		t.Errorf("self mirror emitted deps: %v", own.AttrStrings("deps"))
	}
	ignored := &common.IgnoreEntry{Value: "b"}
	cfg.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{ignored}}
	skipped := rule.NewRule(binaryKind, "skipped")
	l.Resolve(cfg, index, nil, skipped, targetImports{mirrorPaths: []string{"b"}}, label.New("", "app", "skipped"))
	if skipped.Attr("deps") != nil || !ignored.Used() {
		t.Errorf("ignored mirror = deps:%v used:%v", skipped.Attr("deps"), ignored.Used())
	}
	if len(l.errors) != 0 {
		t.Errorf("mirror errors = %v", l.errors)
	}
}

func TestResolveMirrorPathWithoutProvider(t *testing.T) {
	for name, tc := range map[string]struct {
		directives []rule.Directive
		imports    targetImports
		want       string
		failed     bool
	}{
		"not named":  {imports: targetImports{mirrorPaths: []string{"missing"}}, failed: true},
		"named":      {imports: targetImports{mirrorPaths: []string{"missing"}, production: []string{"missing"}}, failed: true},
		"written":    {imports: targetImports{mirrorPaths: []string{"missing"}, writtenDeps: []string{"//lib:missing"}}, want: "//lib:missing"},
		"resolve":    {directives: []rule.Directive{{Key: "resolve", Value: "rust missing //lib:other"}}, imports: targetImports{mirrorPaths: []string{"missing"}}, want: "//lib:other"},
		"not a path": {imports: targetImports{pathRefs: []string{"missing"}}},
	} {
		t.Run(name, func(t *testing.T) {
			l := &rustLang{}
			cfg := fixture.ResolverConfig(t, tc.directives)
			r := rule.NewRule(binaryKind, "app")
			l.Resolve(cfg, resolverIndex(l), nil, r, tc.imports, label.New("", "app", "app"))
			if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
				t.Errorf("deps = %q, want %q", got, tc.want)
			}
			if !tc.failed {
				if len(l.errors) != 0 {
					t.Errorf("errors = %v, want none", l.errors)
				}
				return
			}
			if len(l.errors) != 1 || l.errors[0].Kind != common.KindUnresolvedImport || l.errors[0].Import != "missing" || l.errors[0].Fix.Directive == "" {
				t.Errorf("errors = %+v, want one unresolved import of missing with a fix", l.errors)
			}
		})
	}
}

func TestResolveDropsWrittenDepsOnRemovedTargets(t *testing.T) {
	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	provider, err := rule.LoadData("BUILD.bazel", "gen", []byte("wire_rust_library(name = \"wire\")\nwire_rust_library(name = \"kept\")\n"))
	if err != nil {
		t.Fatal(err)
	}
	common.ConfigureBuildGraph(cfg, "gen", provider)
	common.MarkRemoved(language.GenerateArgs{Config: cfg, File: provider, Rel: "gen"}, nil, []*rule.Rule{rule.NewRule("wire_rust_library", "wire")}, nil)
	deps := []string{"//gen:kept", "//gen:wire"}
	r := rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, resolverIndex(l), nil, r, targetImports{noManifest: true, production: []string{"wire"}, listed: deps, writtenDeps: deps}, label.New("", "app", "a"))
	if got := r.AttrStrings("deps"); !slices.Equal(got, []string{"//gen:kept"}) {
		t.Errorf("deps = %q, want only //gen:kept", got)
	}
	if len(l.errors) != 1 || l.errors[0].Import != "wire" {
		t.Errorf("errors = %v, want one for the import of the removed crate", l.errors)
	}
}

func TestResolvePathRefs(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"lib/b", "b"}, struct{ pkg, name string }{"lib/t", "t"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	lib := rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, index, nil, lib, targetImports{pathRefs: []string{"b", "missing"}, pathRefsTest: []string{"t"}}, label.New("", "app", "a"))
	if got := strings.Join(lib.AttrStrings("deps"), ","); got != "//lib/b" {
		t.Errorf("library deps = %q, want //lib/b", got)
	}
	test := rule.NewRule(testKind, "a_test")
	l.Resolve(cfg, index, nil, test, targetImports{pathRefsTest: []string{"t", "missing"}}, label.New("", "app", "a_test"))
	if got := strings.Join(test.AttrStrings("deps"), ","); got != "//lib/t" {
		t.Errorf("test deps = %q, want //lib/t", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("path ref errors = %v", l.errors)
	}
}

func TestResolveKeepsWrittenDepsOfPathRefs(t *testing.T) {
	for name, c := range map[string]struct {
		written, refs, want []string
		failure             string
	}{
		"a crate of a hub":              {written: []string{"@crates//:tar", "@crates//:other"}, refs: []string{"other", "tar"}, want: []string{"@crates//:other", "@crates//:tar"}},
		"a crate with a hyphen":         {written: []string{"@crates//:yaml-serde"}, refs: []string{"yaml_serde"}, want: []string{"@crates//:yaml-serde"}},
		"a macro of this repository":    {written: []string{"//gen:wire"}, refs: []string{"wire"}, want: []string{"//gen:wire"}},
		"an unused dep":                 {written: []string{"@crates//:tar"}},
		"a crate under another name":    {written: []string{"@crates//:md-5"}, refs: []string{"digest_md5"}, failure: `no import needs dep "@crates//:md-5", but no known crate provides the path root digest_md5; add "# gazelle:resolve rust <crate> @crates//:md-5"`},
		"a path that is not a crate":    {refs: []string{"local"}},
		"a repository dep with no user": {written: []string{"//gen:wire"}, refs: []string{"local"}},
	} {
		t.Run(name, func(t *testing.T) {
			l := &rustLang{}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.Exts[languageName] = &rustConfig{}
			r := rule.NewRule(testKind, "a_test")
			l.Resolve(cfg, resolverIndex(l), nil, r, targetImports{pathRefs: c.refs, writtenDeps: c.written}, label.New("", "app", "a_test"))
			if got := r.AttrStrings("deps"); !slices.Equal(got, c.want) {
				t.Errorf("deps = %q, want %q", got, c.want)
			}
			if c.failure == "" && len(l.errors) != 0 || c.failure != "" && (len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, c.failure)) {
				t.Errorf("errors = %v, want %q", l.errors, c.failure)
			}
		})
	}
}

func TestLostDepsOfCratesWithTheirOwnModules(t *testing.T) {
	run := "use super::*;\npub fn run() { parser::parse() }\n"
	mapped := "# gazelle:resolve rust anyhow @crates//:anyhow"
	for name, c := range map[string]struct {
		files             map[string]string
		build, directives string
		failure           string
	}{
		"a library": {
			files: map[string]string{"src/lib.rs": "mod parser;\nmod run;\n", "src/parser.rs": "", "src/run.rs": run},
			build: `rust_library(name = "app", crate_root = "src/lib.rs", srcs = ["src/lib.rs"], deps = ["@crates//:anyhow"])`,
		},
		"a binary": {
			files: map[string]string{"src/main.rs": "mod parser;\nmod run;\nfn main() {}\n", "src/parser.rs": "", "src/run.rs": run},
			build: `rust_binary(name = "app", crate_root = "src/main.rs", srcs = ["src/main.rs"], deps = ["@crates//:anyhow"])`,
		},
		"a test": {
			files: map[string]string{"a_test.rs": "mod parser;\nmod run;\n#[test]\nfn t() {}\n", "parser.rs": "", "run.rs": run},
			build: `rust_test(name = "a_test", srcs = ["a_test.rs"], deps = ["@crates//:anyhow"])`,
		},
		"a module that a glob of the crate brings in": {
			files: map[string]string{"src/lib.rs": "mod parts;\nmod run;\n", "src/parts.rs": "pub mod parser {}\n", "src/run.rs": "use crate::parts::*;\npub fn run() { parser::parse() }\n"},
			build: `rust_library(name = "app", crate_root = "src/lib.rs", srcs = ["src/lib.rs"], deps = ["@crates//:anyhow"])`,
		},
		"a dep that is mapped": {
			files:      map[string]string{"src/lib.rs": "pub fn run() { other::parse() }\n"},
			build:      `rust_library(name = "app", crate_root = "src/lib.rs", srcs = ["src/lib.rs"], deps = ["@crates//:anyhow"])`,
			directives: mapped,
		},
		"a dep that is not mapped": {
			files:      map[string]string{"src/lib.rs": "pub fn run() { other::parse() }\n"},
			build:      `rust_library(name = "app", crate_root = "src/lib.rs", srcs = ["src/lib.rs"], deps = ["@crates//:anyhow", "@crates//:md-5"])`,
			directives: mapped,
			failure:    `no import needs dep "@crates//:md-5", but no known crate provides the path root other;`,
		},
	} {
		t.Run(name, func(t *testing.T) {
			files := make(map[string]string, len(c.files))
			for file, content := range c.files {
				files["tests/app/"+file] = content
			}
			args := fixture.Args(t, "tests/app", files, nil)
			file, err := rule.LoadData("BUILD.bazel", "tests/app", []byte(c.directives+"\n"+c.build))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, file.Directives)
			cfg.RepoRoot, cfg.ValidBuildFileNames = args.Config.RepoRoot, args.Config.ValidBuildFileNames
			args.Config, args.File = cfg, file
			l := &rustLang{}
			l.Configure(cfg, "tests/app", file)
			result := l.GenerateRules(withSubdirs(args))
			if len(result.Gen) == 0 {
				t.Fatalf("no rules, errors = %v", l.errors)
			}
			for i, r := range result.Gen {
				l.Resolve(cfg, resolverIndex(l), nil, r, result.Imports[i], label.New("", "tests/app", r.Name()))
				if got := r.AttrStrings("deps"); len(got) != 0 {
					t.Errorf("deps of %s = %q, want none", r.Name(), got)
				}
			}
			if c.failure == "" && len(l.errors) != 0 || c.failure != "" && (len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, c.failure)) {
				t.Errorf("errors = %v, want %q", l.errors, c.failure)
			}
		})
	}
}

func TestGenerateCargoLibraryVisibility(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n")
	fixture.Write(t, root, "src/lib.rs", "")
	fixture.Write(t, root, "src/main.rs", "fn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("generation errors = %v", l.errors)
	}
	for _, r := range result.Gen {
		switch r.Kind() {
		case libraryKind:
			if got := strings.Join(r.AttrStrings("visibility"), ","); got != "//visibility:public" {
				t.Errorf("lib visibility = %q, want //visibility:public", got)
			}
		case binaryKind:
			if r.Attr("visibility") != nil {
				t.Errorf("bin visibility = %v, want none", r.Attr("visibility"))
			}
		}
	}
	f := rule.EmptyFile("BUILD.bazel", "")
	pkg := rule.NewRule("package", "")
	pkg.SetAttr("default_visibility", []string{"//visibility:public"})
	f.Rules = append(f.Rules, pkg)
	owned := &rustLang{}
	kept := owned.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}, File: f}))
	if len(owned.errors) != 0 {
		t.Fatalf("generation errors = %v", owned.errors)
	}
	for _, r := range kept.Gen {
		if isLibraryKind(r.Kind()) && r.Attr("visibility") != nil {
			t.Errorf("%s visibility = %v, want none under file default", r.Name(), r.Attr("visibility"))
		}
	}
}

func TestSourceFilesBoundaries(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "pkg/src/lib.rs", "")
	fixture.Write(t, root, "pkg/src/.hidden/no.rs", "")
	fixture.Write(t, root, "pkg/src/nested/BUILD.bazel", "")
	fixture.Write(t, root, "pkg/src/nested/no.rs", "")
	fixture.Write(t, root, "pkg/src/plain/BUILD", "")
	fixture.Write(t, root, "pkg/src/plain/no.rs", "")
	fixture.Write(t, root, "pkg/src/dir/BUILD/notes.txt", "")
	fixture.Write(t, root, "pkg/src/dir/yes.rs", "")
	fixture.Write(t, root, "pkg/tests/smoke.rs", "")
	files, err := sourceFiles(&config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames}, "pkg", nil)
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(files, ","); got != "pkg/src/dir/yes.rs,pkg/src/lib.rs,pkg/tests/smoke.rs" {
		t.Errorf("source files = %q", got)
	}
}

func TestGenerateEmptyNoRootAndSourceError(t *testing.T) {
	l := &rustLang{}
	root := t.TempDir()
	if result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root})); len(result.Gen) != 0 {
		t.Errorf("empty generation = %+v", result)
	}
	fixture.Write(t, root, "src/helper.rs", "")
	if result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root})); len(result.Gen) != 0 {
		t.Errorf("no-root generation = %+v", result)
	}
	missing := filepath.Join(root, "gone")
	if _, err := sourceFiles(&config.Config{RepoRoot: root}, "gone", nil); err == nil {
		t.Error("missing source directory accepted")
	}
	failed := &rustLang{}
	failed.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: missing, Rel: "gone"}))
	if len(failed.errors) != 1 {
		t.Errorf("GenerateRules source error = %v", failed.errors)
	}
	fixture.Write(t, root, "plain-file", "content")
	if _, err := sourceFiles(&config.Config{RepoRoot: root}, "plain-file", nil); err != nil {
		t.Errorf("single-file scan failed: %v", err)
	}
	bad := t.TempDir()
	fixture.Write(t, bad, "src/lib.rs", "mod missing;\n")
	broken := &rustLang{}
	broken.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: bad}, Dir: bad}))
	if len(broken.errors) != 1 || !strings.Contains(broken.errors[0].Message, "orphan module") {
		t.Errorf("source parse errors = %v", broken.errors)
	}
}

func TestGenerateCargoImplicitFailure(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n")
	fixture.Write(t, root, "tests/---.rs", "")
	l := &rustLang{}
	l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}}))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "empty target name") || strings.Count(l.errors[0].Message, "rust: ") != 1 {
		t.Errorf("implicit target errors = %v", l.errors)
	}
}

func TestGenerateExistingNameCollisions(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "crates/demo/src/lib.rs", "")
	f := rule.EmptyFile("BUILD.bazel", "crates/demo")
	f.Rules = append(f.Rules, rule.NewRule("filegroup", "demo"))
	l := &rustLang{}
	l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "crates/demo"), Rel: "crates/demo", File: f}))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "existing filegroup") {
		t.Errorf("source collision errors = %v", l.errors)
	}

	cargoRoot := t.TempDir()
	fixture.Write(t, cargoRoot, "Cargo.toml", "[package]\nname = \"app\"\n")
	fixture.Write(t, cargoRoot, "src/lib.rs", "")
	cargoFile := rule.EmptyFile("BUILD.bazel", "")
	cargoFile.Rules = append(cargoFile.Rules, rule.NewRule("filegroup", "app"))
	cargo := &rustLang{}
	cargo.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: cargoRoot}, Dir: cargoRoot, RegularFiles: []string{"Cargo.toml"}, File: cargoFile}))
	if len(cargo.errors) != 1 || !strings.Contains(cargo.errors[0].Message, "existing filegroup") {
		t.Errorf("Cargo collision errors = %v", cargo.errors)
	}
}

func TestCargoImportValidationAndExpressions(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app-name",
		normalDeps:  map[string]cargoDependency{"normal": {external: true}, "local": {}},
		devDeps:     map[string]cargoDependency{"dev": {external: true}, "local_dev": {}},
	}
	imports := targetImports{production: []string{"normal", "local"}, test: []string{"dev", "local_dev"}}
	cfg := &config.Config{}
	if err := validateCargoImports(cfg, manifest, libraryKind, imports); err != nil {
		t.Fatal(err)
	}
	if err := validateCargoImports(cfg, manifest, libraryKind, targetImports{production: []string{"unknown"}}); err != nil {
		t.Errorf("undeclared production import rejected: %v", err)
	}
	if err := validateCargoImports(cfg, manifest, libraryKind, targetImports{production: []string{"dev"}}); err == nil {
		t.Error("dev-only production import accepted")
	}
	if got := localCargoImports(cfg, manifest, targetImports{production: []string{"unknown", "normal"}}, false); strings.Join(got.production, ",") != "unknown" || !got.deferred["unknown"] || got.deferred["normal"] {
		t.Errorf("undeclared production locals = %+v, want [unknown] deferred", got)
	}
	if err := validateCargoImports(cfg, manifest, testKind, targetImports{production: []string{"dev"}}); err != nil {
		t.Errorf("test dev import rejected: %v", err)
	}
	if err := validateCargoImports(cfg, manifest, testKind, targetImports{test: []string{"unknown"}}); err != nil {
		t.Errorf("undeclared test import rejected: %v", err)
	}
	if got := localCargoImports(cfg, manifest, targetImports{test: []string{"unknown", "app_name"}}, true); strings.Join(got.test, ",") != "unknown" || !got.deferred["unknown"] {
		t.Errorf("undeclared test locals = %+v, want [unknown] deferred", got)
	}
	if err := validateCargoImports(cfg, manifest, libraryKind, targetImports{production: []string{"app_name"}}); err != nil {
		t.Errorf("self import rejected: %v", err)
	}
	if err := validateCargoImports(cfg, manifest, binaryKind, targetImports{test: []string{"app_name"}}); err != nil {
		t.Errorf("self test import rejected: %v", err)
	}
	if err := validateExampleImports(cfg, manifest, targetImports{production: []string{"app_name"}}); err != nil {
		t.Errorf("example self import rejected: %v", err)
	}
	renamedLib := &cargoManifest{
		packageName: "app-name",
		targets:     []cargoTarget{{kind: libraryKind, name: "app-name", crateName: "core_api"}},
	}
	if self, err := selfImport(renamedLib, "core_api"); err != nil || !self {
		t.Errorf("selfImport(core_api) = %v, %v, want lib crate name to match", self, err)
	}
	if self, err := selfImport(renamedLib, "app_name"); err != nil || self {
		t.Errorf("selfImport(app_name) = %v, %v, want the [lib] name to win over the package name", self, err)
	}
	if !undeclaredImport(&config.Config{}, renamedLib, "app_name") || undeclaredImport(&config.Config{}, renamedLib, "core_api") {
		t.Error("undeclaredImport did not use the [lib] crate name")
	}
	bad := &cargoManifest{packageName: "a.b"}
	if err := validateCargoImports(cfg, bad, libraryKind, targetImports{production: []string{"x"}}); err == nil || !strings.Contains(err.Error(), "not a Cargo crate name") {
		t.Errorf("bad package name error = %v", err)
	}
	local := localCargoImports(cfg, manifest, imports, true)
	if strings.Join(local.production, ",") != "local" || strings.Join(local.test, ",") != "local_dev" {
		t.Errorf("local imports = %+v", local)
	}
	r := rule.NewRule(libraryKind, "app")
	setCargoAttrs(r, manifest, true, importedCrates(imports, true), nil, hubCrates{}, false)
	if r.Attr("deps") == nil || r.Attr("aliases") == nil {
		t.Errorf("Cargo expressions missing")
	}
	call := cargoCall("aliases", true)
	if call.Merge(nil) == nil || (crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}).Merge(nil) == nil {
		t.Error("generated expressions did not merge")
	}
	withoutDev := localCargoImports(cfg, manifest, imports, false)
	if len(withoutDev.test) != 0 {
		t.Errorf("production local imports include dev: %+v", withoutDev)
	}
	empty := rule.NewRule(libraryKind, "empty")
	setCargoAttrs(empty, manifest, false, importedCrates(imports, false), nil, hubCrates{}, false)
	if empty.Attr("deps") == nil || empty.Attr("aliases") == nil {
		t.Errorf("all-declared Cargo attrs = deps:%v aliases:%v", empty.Attr("deps"), empty.Attr("aliases"))
	}
	dashedManifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{"quick_xml": {external: true, label: "quick-xml"}, "serde_json": {external: true, label: "serde_json"}},
		devDeps:     map[string]cargoDependency{},
	}
	dashed := rule.NewRule(libraryKind, "dashed")
	setCargoAttrs(dashed, dashedManifest, false, map[string]bool{"quick_xml": true, "serde_json": true}, nil, hubCrates{}, false)
	if got := exprString(dashed.Attr("deps")); got != `all_crate_deps(normal = True)` {
		t.Errorf("dashed deps = %s", got)
	}
	if got := dashed.Attr("aliases"); got != nil {
		t.Errorf("dashed aliases = %s, want none without renamed or path deps", exprString(got))
	}
	if got := exactCrateLabels(dashedManifest, false, map[string]bool{"quick_xml": true}, nil, "crates", unversioned(dashedManifest), false); !reflect.DeepEqual(got, map[string]string{"@crates//quick-xml": ""}) {
		t.Errorf("dashed labels = %v, want the package-name hub label", got)
	}
}

func TestLibNameImportsNeedAnUnimportedExternalDep(t *testing.T) {
	cfg := fixture.ResolverConfig(t, nil)
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{"md_5": {external: true, label: "md-5"}, "anyhow": {external: true, label: "anyhow"}},
		devDeps:     map[string]cargoDependency{},
	}
	if got := libNameImports(cfg, manifest, map[string]bool{"md5": true, "anyhow": true}, false); !got["md5"] || got["anyhow"] {
		t.Errorf("lib-name imports = %v, want md5", got)
	}
	if got := libNameImports(cfg, manifest, map[string]bool{"md5": true, "md_5": true, "anyhow": true}, false); len(got) != 0 {
		t.Errorf("all externals imported: lib-name imports = %v, want none", got)
	}
	if got := libNameImports(cfg, manifest, map[string]bool{"md55": true, "anyhow": true}, false); len(got) != 0 {
		t.Errorf("typo: lib-name imports = %v, want none", got)
	}
	typo := localCargoImports(cfg, manifest, targetImports{production: []string{"md55"}}, false)
	if !typo.deferred["md55"] || typo.libNames["md55"] {
		t.Errorf("typo imports = %+v, want md55 deferred and not a lib name", typo)
	}
	r := rule.NewRule(binaryKind, "tool")
	setCargoAttrs(r, manifest, false, map[string]bool{"md5": true, "anyhow": true}, map[string]bool{"md5": true}, hubCrates{}, false)
	if got := exprString(r.Attr("deps")); got != `all_crate_deps(normal = True)` {
		t.Errorf("lib-name deps = %s", got)
	}
	local := localCargoImports(cfg, manifest, targetImports{production: []string{"md5"}}, false)
	if !local.deferred["md5"] || !local.libNames["md5"] {
		t.Errorf("local imports = %+v, want md5 deferred as a lib name", local)
	}
}

func exprString(e bzl.Expr) string {
	return strings.TrimSpace(bzl.FormatString(&bzl.File{Stmt: []bzl.Expr{e}}))
}

func TestCargoAttrsUseAllCrateDeps(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte(`[package]
name = "app"
version = "0.1.0"

[target.'cfg(unix)'.dependencies]
libc = "0.2"
`))
	if err != nil {
		t.Fatal(err)
	}
	lib := rule.NewRule(libraryKind, "app")
	setCargoAttrs(lib, manifest, false, map[string]bool{"libc": true}, nil, hubCrates{}, false)
	if got := exprString(lib.Attr("deps")); got != `all_crate_deps(normal = True)` {
		t.Errorf("cfg deps = %s", got)
	}
	test := rule.NewRule(testKind, "app_test")
	setCargoAttrs(test, manifest, true, map[string]bool{"libc": true}, nil, hubCrates{}, false)
	if got := exprString(test.Attr("deps")); got != `all_crate_deps(normal = True, normal_dev = True)` {
		t.Errorf("test deps = %s", got)
	}
	devOnly := &cargoManifest{packageName: "app", devDeps: map[string]cargoDependency{"x": {external: true}}}
	prod := rule.NewRule(libraryKind, "app")
	setCargoAttrs(prod, devOnly, false, map[string]bool{"x": true}, nil, hubCrates{}, false)
	if got := exprString(prod.Attr("deps")); got != "[]" {
		t.Errorf("dev-only library deps = %s, want []", got)
	}
}

func TestCargoAttrsSkipUnimportedCrates(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{"ruzstd": {external: true, label: "ruzstd"}, "serde_json": {external: true, label: "serde_json"}},
		devDeps:     map[string]cargoDependency{"tempfile": {external: true, label: "tempfile"}},
	}
	bin := rule.NewRule(binaryKind, "probe")
	setCargoAttrs(bin, manifest, false, map[string]bool{"dx_nested": true}, nil, hubCrates{}, false)
	if got := exprString(bin.Attr("deps")); got != "[]" {
		t.Errorf("unimported crates deps = %s, want []", got)
	}
	unused := crateDepsCall{call: cargoCall("all_crate_deps", false), external: true, unused: true}
	if got := exprString(unused.Merge(allCrateDepsFileExpr("//x"))); got != `all_crate_deps(normal = True) + ["//x"]` {
		t.Errorf("unused merge = %s, want the file's call kept", got)
	}
	if got := exprString(unused.Merge(rule.ExprFromValue([]string{"//x"}))); got != `["//x"]` {
		t.Errorf("unused merge = %s, want no call added", got)
	}
	all := rule.NewRule(testKind, "all_test")
	allUsed := map[string]bool{"ruzstd": true, "serde_json": true, "tempfile": true}
	setCargoAttrs(all, manifest, true, allUsed, nil, hubCrates{}, false)
	if got := exprString(all.Attr("deps")); got != `all_crate_deps(normal = True, normal_dev = True)` {
		t.Errorf("every crate imported deps = %s", got)
	}
	if got := exactCrateLabels(manifest, true, allUsed, nil, "crates", unversioned(manifest), false); got != nil {
		t.Errorf("every crate imported labels = %v, want none next to all_crate_deps", got)
	}
	if got := exactCrateLabels(manifest, true, allUsed, nil, "crates", unversioned(manifest), true); len(got) != len(allUsed) {
		t.Errorf("unit test of an exact crate labels = %v, want every crate listed", got)
	}
	test := rule.NewRule(testKind, "probe_test")
	setCargoAttrs(test, manifest, true, map[string]bool{"tempfile": true}, nil, hubCrates{}, true)
	if got := exprString(test.Attr("deps")); got != "[]" {
		t.Errorf("dev import deps = %s, want no all_crate_deps call", got)
	}
	if got := exactCrateLabels(manifest, true, map[string]bool{"tempfile": true}, nil, "crates", unversioned(manifest), false); !reflect.DeepEqual(got, map[string]string{"@crates//tempfile": ""}) {
		t.Errorf("dev import labels = %v", got)
	}
	exact := crateDepsCall{call: cargoCall("all_crate_deps", true), external: true, exact: true}
	if got := exprString(exact.Merge(allCrateDepsFileExpr("//x"))); got != `["//x"]` {
		t.Errorf("exact merge = %s, want the file's call dropped", got)
	}
}

func TestCargoAttrsExactLabels(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte(`[package]
name = "app"
version = "0.1.0"

[dependencies]
anyhow = "1"
json = { package = "serde_json", version = "1" }
md-5 = "0.10"

[target.'cfg(unix)'.dependencies]
libc = "0.2"
`))
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name     string
		used     map[string]bool
		libNames map[string]bool
		want     map[string]string
	}{
		{"renamed crate gets an alias", map[string]bool{"json": true}, nil, map[string]string{"@crates//serde_json": "json"}},
		{"lib name maps to its package", map[string]bool{"md5": true}, map[string]bool{"md5": true}, map[string]string{"@crates//md-5": ""}},
		{"target-specific crate keeps all_crate_deps", map[string]bool{"anyhow": true, "libc": true}, nil, nil},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := exactCrateLabels(manifest, false, tc.used, tc.libNames, "crates", unversioned(manifest), false); !reflect.DeepEqual(got, tc.want) {
				t.Errorf("labels = %v, want %v", got, tc.want)
			}
		})
	}
	l := &rustLang{}
	r := rule.NewRule(libraryKind, "app")
	r.SetAttr("aliases", cargoCall("aliases", false))
	l.Resolve(fixture.ResolverConfig(t, nil), resolverIndex(l), nil, r, targetImports{crateLabels: map[string]string{"@crates//serde_json": "json", "@crates//anyhow": ""}}, label.New("", "app", "app"))
	if got := exprString(r.Attr("deps")); got != `["@crates//anyhow", "@crates//serde_json"]` {
		t.Errorf("resolved deps = %s", got)
	}
	if got := exprString(r.Attr("aliases")); got != `aliases() | {"@crates//serde_json": "json"}` {
		t.Errorf("resolved aliases = %s", got)
	}
}

func TestDepsMergeKeepsHandSelects(t *testing.T) {
	file, err := bzl.Parse("BUILD.bazel", []byte(`x = ["//cli/process:dx_process"] + select({
    "@platforms//os:windows": [],
    "//conditions:default": ["//cli/os_sys:dx_os_sys"],
})
`))
	if err != nil {
		t.Fatal(err)
	}
	hand := common.MustAs[*bzl.AssignExpr](file.Stmt[0]).RHS
	const kept = `["//cli/process:dx_process"] + select({
    "@platforms//os:windows": [],
    "//conditions:default": ["//cli/os_sys:dx_os_sys"],
})`
	none := crateDepsCall{call: cargoCall("all_crate_deps", false)}
	if got := exprString(none.Merge(hand)); got != kept {
		t.Errorf("crate deps merge = %s, want the select kept", got)
	}
	resolved := depsConcatExpr{extra: []string{"//cli/process:dx_process"}}
	if got := exprString(resolved.Merge(hand)); got != kept {
		t.Errorf("resolved deps merge = %s, want the select kept", got)
	}
	single, err := bzl.Parse("BUILD.bazel", []byte("x = all_crate_deps(normal = True) + [\n    \"//cli/process:dx_process\",\n] + select({\"//conditions:default\": []})\n"))
	if err != nil {
		t.Fatal(err)
	}
	call := crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}
	if got := exprString(call.Merge(common.MustAs[*bzl.AssignExpr](single.Stmt[0]).RHS)); !strings.Contains(got, "[\n    \"//cli/process:dx_process\",\n]") {
		t.Errorf("one-label merge = %s, want the list kept on its own lines", got)
	}
	owned := depsConcatExpr{extra: []string{"//cli/process:dx_process"}, platform: map[string][]string{"@platforms//os:linux": {"//cli/os_sys:dx_os_sys"}}}
	if got := exprString(owned.Merge(hand)); strings.Contains(got, "windows") {
		t.Errorf("managed select merge = %s, want the generated select only", got)
	}
}

func TestCrateDepsMergeKeepsFileLabels(t *testing.T) {
	call := crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}
	merged := call.Merge(allCrateDepsFileExpr("//x"))
	if got := exprString(merged); got != `all_crate_deps(normal = True) + ["//x"]` {
		t.Errorf("merged deps = %s", got)
	}
}

func TestCrateDepsLeavePathDepsToResolvedLabels(t *testing.T) {
	external, local := cargoDependency{external: true, label: "serde"}, cargoDependency{label: "wide", depPath: "../wide"}
	normalPath := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{"serde": external, "wide": local}}
	devPath := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{"serde": external}, devDeps: map[string]cargoDependency{"wide": local}}
	for name, tc := range map[string]struct {
		manifest   *cargoManifest
		includeDev bool
		want       string
	}{
		"normal path":            {normalPath, false, `all_crate_deps(normal = True, cargo_only = True)`},
		"normal path, test":      {normalPath, true, `all_crate_deps(normal = True, normal_dev = True, cargo_only = True)`},
		"dev path, out of scope": {devPath, false, `all_crate_deps(normal = True)`},
		"dev path, test":         {devPath, true, `all_crate_deps(normal = True, normal_dev = True, cargo_only = True)`},
	} {
		r := rule.NewRule(libraryKind, "app")
		setCargoAttrs(r, tc.manifest, tc.includeDev, map[string]bool{"serde": true}, nil, hubCrates{}, false)
		if got := exprString(r.Attr("deps")); got != tc.want {
			t.Errorf("%s: deps = %s, want %s", name, got, tc.want)
		}
	}
	unused := rule.NewRule(libraryKind, "app")
	policy := setCargoAttrs(unused, normalPath, false, map[string]bool{"wide": true}, nil, hubCrates{}, false)
	for name, tc := range map[string]struct {
		labels []string
		hand   bzl.Expr
		want   string
	}{
		"resolved label":     {[]string{"//wide"}, allCrateDepsFileExpr("//wide"), `all_crate_deps(normal = True, cargo_only = True) + ["//wide"]`},
		"written cargo_only": {[]string{"//wide"}, withCratesOnly(allCrateDepsFileExpr()), `all_crate_deps(normal = True, cargo_only = True) + ["//wide"]`},
		"no resolved label":  {nil, allCrateDepsFileExpr(), `all_crate_deps(normal = True)`},
	} {
		if got := exprString(depsConcatExpr{extra: tc.labels, policy: policy}.Merge(tc.hand)); got != tc.want {
			t.Errorf("%s: kept call = %s, want %s", name, got, tc.want)
		}
	}
}

func TestCallInAConstantHoldsPathDeps(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{"serde": {external: true, label: "serde"}, "wide": {label: "wide", depPath: "../wide"}},
		devDeps:     map[string]cargoDependency{"fakes": {label: "fakes", depPath: "../fakes"}},
	}
	for name, tc := range map[string]struct{ constant, hand, want string }{
		"every normal crate": {"all_crate_deps(normal = True)", `CRATES`, `CRATES + ["//fakes"]`},
		"no scope":           {"all_crate_deps()", `CRATES`, `CRATES + ["//fakes"]`},
		"both scopes":        {"all_crate_deps(normal = True, normal_dev = True)", `CRATES`, `CRATES`},
		"written twice":      {"all_crate_deps(normal = True)", `CRATES + ["//wide"]`, `CRATES + ["//fakes"]`},
		"registry only":      {"all_crate_deps(normal = True, cargo_only = True)", `CRATES`, `CRATES + ["//fakes", "//wide"]`},
	} {
		file, err := rule.LoadData("BUILD.bazel", "app", []byte("CRATES = "+tc.constant+"\nrust_library(name = \"app\", deps = "+tc.hand+")\n"))
		if err != nil {
			t.Fatal(err)
		}
		policy := setCargoAttrs(rule.NewRule(testKind, "app"), manifest, true, map[string]bool{"serde": true}, nil, hubCrates{}, false)
		policy.file, policy.from = file, label.New("", "app", "app")
		if got := exprString(depsConcatExpr{extra: []string{"//fakes", "//wide"}, policy: policy}.Merge(file.Rules[0].Attr("deps"))); got != tc.want {
			t.Errorf("%s: deps = %s, want %s", name, got, tc.want)
		}
	}
}

func TestCargoImportResolveOverrides(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{},
		devDeps:     map[string]cargoDependency{},
	}
	c := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust mapped //pkg:target"}})
	mapped := targetImports{production: []string{"mapped"}}
	if err := validateCargoImports(c, manifest, libraryKind, mapped); err != nil {
		t.Errorf("mapped import rejected: %v", err)
	}
	if err := validateCargoImports(c, manifest, libraryKind, targetImports{production: []string{"mapped", "unknown"}}); err != nil {
		t.Errorf("undeclared import rejected: %v", err)
	}
	if got := localCargoImports(c, manifest, targetImports{production: []string{"mapped", "unknown"}}, false); got.deferred["mapped"] || !got.deferred["unknown"] {
		t.Errorf("deferred = %v, want only unknown", got.deferred)
	}
	local := localCargoImports(c, manifest, mapped, false)
	if strings.Join(local.production, ",") != "mapped" {
		t.Errorf("mapped local imports = %+v, want [mapped]", local)
	}
	c.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{{Value: "mapped"}}}
	if err := validateCargoImports(c, manifest, libraryKind, mapped); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("mapping/ignore conflict not reported: %v", err)
	}
}

func TestResolvePreservesCrateDeps(t *testing.T) {
	l := &rustLang{}
	resolveSibling := func(r *rule.Rule) {
		l.Resolve(fixture.ResolverConfig(t, nil), resolverIndex(l), nil, r,
			targetImports{siblingLib: "core"}, label.New("", "pkg", "tool"))
	}
	fresh := rule.NewRule(binaryKind, "tool")
	resolveSibling(fresh)
	if got := strings.Join(fresh.AttrStrings("deps"), ","); got != ":core" {
		t.Errorf("fresh deps = %q, want :core", got)
	}
	listed := rule.NewRule(binaryKind, "tool")
	listed.SetAttr("deps", []string{":other"})
	resolveSibling(listed)
	if got := strings.Join(listed.AttrStrings("deps"), ","); got != ":core,:other" {
		t.Errorf("listed deps = %q, want :core,:other", got)
	}
	called := rule.NewRule(binaryKind, "tool")
	called.SetAttr("deps", crateDepsCall{call: cargoCall("all_crate_deps", false), external: true})
	resolveSibling(called)
	concat, ok := called.Attr("deps").(*bzl.BinaryExpr)
	if !ok || concat.Op != "+" {
		t.Fatalf("concat deps = %#v, want all_crate_deps + labels", called.Attr("deps"))
	}
	if _, found := concat.X.(*bzl.CallExpr); !found {
		t.Errorf("concat base = %T, want all_crate_deps call", concat.X)
	}
	var extra []string
	if list, listOK := concat.Y.(*bzl.ListExpr); listOK {
		for _, item := range list.List {
			if s, sOK := item.(*bzl.StringExpr); sOK {
				extra = append(extra, s.Value)
			}
		}
	}
	if strings.Join(extra, ",") != ":core" {
		t.Errorf("concat extra = %q, want :core", strings.Join(extra, ","))
	}
}

func TestResolveDedupesSiblingLibDuplicate(t *testing.T) {
	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust quality_result //core/quality/result:quality_result"}})
	r := rule.NewRule(binaryKind, "print_result")
	l.Resolve(cfg, resolverIndex(l), nil, r,
		targetImports{production: []string{"quality_result"}, siblingLib: "quality_result"},
		label.New("rules_dx", "core/quality/result", "print_result"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != ":quality_result" {
		t.Errorf("deps = %q, want :quality_result", got)
	}
	from := label.New("", "core/quality/result", "print_result")
	deps := map[string]bool{
		"//other/pkg:quality_result":           true,
		"@third//core/quality/result:tool":     true,
		"//core/quality/result:quality_result": true,
	}
	addLocalDep(deps, from, "quality_result")
	got := slices.Sorted(maps.Keys(deps))
	want := "//other/pkg:quality_result,:quality_result,@third//core/quality/result:tool"
	if strings.Join(got, ",") != want {
		t.Errorf("deps = %q, want %q", strings.Join(got, ","), want)
	}
}

func strListExpr(values ...string) *bzl.ListExpr {
	list := make([]bzl.Expr, len(values))
	for i, v := range values {
		list[i] = &bzl.StringExpr{Value: v}
	}
	return &bzl.ListExpr{List: list}
}

func allCrateDepsFileExpr(tail ...string) bzl.Expr {
	call := &bzl.CallExpr{X: &bzl.Ident{Name: "all_crate_deps"}, List: []bzl.Expr{
		&bzl.AssignExpr{LHS: &bzl.Ident{Name: "normal"}, Op: "=", RHS: &bzl.Ident{Name: "True"}},
	}}
	if len(tail) == 0 {
		return call
	}
	return &bzl.BinaryExpr{X: call, Op: "+", Y: strListExpr(tail...)}
}

func tailStrings(t *testing.T, e bzl.Expr) []string {
	t.Helper()
	bin, ok := e.(*bzl.BinaryExpr)
	if !ok || bin.Op != "+" {
		t.Fatalf("merged deps is %T, want + concat", e)
	}
	list, ok := bin.Y.(*bzl.ListExpr)
	if !ok {
		t.Fatalf("concat tail is %T, want list", bin.Y)
	}
	var out []string
	for _, item := range list.List {
		s, sOK := item.(*bzl.StringExpr)
		if !sOK {
			t.Fatalf("tail item is %T, want string", item)
		}
		out = append(out, s.Value)
	}
	return out
}

func TestDepsMergePreservesHandLabels(t *testing.T) {
	src := rule.NewRule("rust_binary", "env")
	src.SetAttr("deps", depsConcatExpr{
		base:  crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}.BzlExpr(),
		extra: []string{":dx_env"},
	})
	dst := rule.NewRule("rust_binary", "env")
	dst.SetAttr("deps", allCrateDepsFileExpr(":dx_env", "@rules_rust//tools/runfiles:runfiles"))
	rule.MergeRules(src, dst, map[string]bool{"deps": true}, "BUILD.bazel")
	got := tailStrings(t, dst.Attr("deps"))
	want := []string{":dx_env", "@rules_rust//tools/runfiles:runfiles"}
	if strings.Join(got, "\x00") != strings.Join(want, "\x00") {
		t.Errorf("merged tail = %q, want %q", got, want)
	}
	again := rule.NewRule("rust_binary", "env")
	again.SetAttr("deps", dst.Attr("deps"))
	rule.MergeRules(src, again, map[string]bool{"deps": true}, "BUILD.bazel")
	if second := tailStrings(t, again.Attr("deps")); strings.Join(second, "\x00") != strings.Join(want, "\x00") {
		t.Errorf("second merge tail = %q, want %q (not idempotent)", second, want)
	}
}

func TestDepsMergeKeepsStaleHandLabels(t *testing.T) {
	src := depsConcatExpr{
		base:  crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}.BzlExpr(),
		extra: []string{":dx_a"},
	}
	merged := src.Merge(allCrateDepsFileExpr(":dx_a", ":old_lib"))
	if got := tailStrings(t, merged); strings.Join(got, "\x00") != ":dx_a\x00:old_lib" {
		t.Errorf("merged tail = %q, want stale :old_lib preserved", got)
	}
}

func TestCrateDepsCallMerge(t *testing.T) {
	call := crateDepsCall{call: cargoCall("all_crate_deps", false), external: true}
	if merged := call.Merge(nil); !isBareCall(merged) {
		t.Errorf("nil merge is %T, want bare *bzl.CallExpr", merged)
	}
	merged := call.Merge(strListExpr(":hand", "//env:marker_proto_rs"))
	if got := tailStrings(t, merged); strings.Join(got, "\x00") != "//env:marker_proto_rs\x00:hand" {
		t.Errorf("merged tail = %q, want hand labels preserved", got)
	}
	merged = call.Merge(allCrateDepsFileExpr())
	if _, ok := merged.(*bzl.CallExpr); !ok {
		t.Errorf("fully managed merge is %T, want bare *bzl.CallExpr", merged)
	}
}

func TestCrateWithoutExternalDepsKeepsHandLabels(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{},
		devDeps:     map[string]cargoDependency{},
	}
	r := rule.NewRule(libraryKind, "app")
	setCargoAttrs(r, manifest, false, nil, nil, hubCrates{}, false)
	if got := exprString(r.Attr("deps")); got != "[]" {
		t.Fatalf("deps attr = %s, want []", got)
	}
	none := crateDepsCall{call: cargoCall("all_crate_deps", false)}
	merged := none.Merge(allCrateDepsFileExpr("//cli/digest:dx_digest", "//cli/process:dx_process"))
	if got := exprString(merged); got != `["//cli/digest:dx_digest", "//cli/process:dx_process"]` {
		t.Errorf("merged deps = %s, want the hand-written labels kept", got)
	}
}

func isBareCall(e bzl.Expr) bool {
	_, ok := e.(*bzl.CallExpr)
	return ok
}

func TestLangCoverageClosure(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "app",
		normalDeps:  map[string]cargoDependency{"shared": {}},
		devDeps:     map[string]cargoDependency{},
	}
	local := localCargoImports(&config.Config{}, manifest, targetImports{test: []string{"shared"}}, true)
	if strings.Join(local.test, ",") != "shared" {
		t.Errorf("local test imports = %+v, want [shared]", local)
	}
	tree := map[string]*FileFacts{"src/lib.rs": {Externs: []ExternCrate{{Name: "serde"}}}}
	imports := importsFor(tree)
	if strings.Join(imports.production, ",") != "serde" {
		t.Errorf("extern imports = %+v, want [serde]", imports)
	}
	aliased := map[string]*FileFacts{"src/lib.rs": {Externs: []ExternCrate{{Name: "result_proto", As: "proto"}}}}
	aliasedImports := importsFor(aliased)
	if strings.Join(aliasedImports.production, ",") != "result_proto" {
		t.Errorf("aliased extern imports = %+v, want [result_proto]", aliasedImports)
	}
	l := &rustLang{}
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/prod", "prod"},
		struct{ pkg, name string }{"lib/helpers", "helpers"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(testKind, "app_test")
	l.Resolve(cfg, index, nil, r, targetImports{production: []string{"prod"}, test: []string{"helpers"}}, label.New("", "app", "app_test"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/helpers,//lib/prod" {
		t.Errorf("test-kind deps = %q", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("test-kind errors = %v", l.errors)
	}
}

func TestImportsForEdition2015(t *testing.T) {
	tree := map[string]*FileFacts{
		"src/lib.rs": mustParse(t, "src/lib.rs", "mod child;\nmod a;\n"),
		"src/a.rs":   mustParse(t, "src/a.rs", "use child::X;\nuse other::Y;\n"),
	}
	if got := strings.Join(importsForEdition(tree, "2015", "src/lib.rs").production, ","); got != "other" {
		t.Errorf("2015 production = %q, want other", got)
	}
	if got := strings.Join(importsForEdition(tree, "2018", "src/lib.rs").production, ","); got != "child,other" {
		t.Errorf("2018 production = %q, want child,other", got)
	}
}

func TestImportsForUseNameIsLocalRoot(t *testing.T) {
	cases := []struct {
		name, edition, source, want string
	}{
		{"module and fn scope", "2021", "use std::process;\nuse serde;\nfn f() {\n    use process::Command;\n    use serde::Serialize;\n}\n", "serde"},
		{"inner module does not inherit", "2021", "use std::process;\nmod inner {\n    use process::Stdio;\n}\n", "process"},
		{"2015 paths start at the crate root", "2015", "use std::process;\nuse process::Command;\n", "process"},
	}
	for _, c := range cases {
		tree := map[string]*FileFacts{"src/lib.rs": mustParse(t, "src/lib.rs", c.source)}
		if got := strings.Join(importsForEdition(tree, c.edition, "src/lib.rs").production, ","); got != c.want {
			t.Errorf("%s: production = %q, want %q", c.name, got, c.want)
		}
	}
}

func TestImportsForModuleScope(t *testing.T) {
	cases := []struct {
		name       string
		files      map[string]string
		production string
		test       string
	}{
		{"nested module is not a root", map[string]string{"src/lib.rs": "mod outer { mod child; }\nuse child::Thing;\n"}, "child", ""},
		{"use beside nested module", map[string]string{"src/lib.rs": "mod outer { mod child; use child::Thing; }\n"}, "", ""},
		{"top-level module", map[string]string{"src/lib.rs": "mod child;\nuse child::Thing;\n"}, "", ""},
		{"test module helpers", map[string]string{"src/lib.rs": "#[cfg(test)]\nmod tests { mod helpers; use helpers::X; }\n"}, "", ""},
		{"module from another file", map[string]string{"src/lib.rs": "mod a;\nmod b;\n", "src/a.rs": "use b::X;\n"}, "b", ""},
		{"child of non-root file", map[string]string{"src/lib.rs": "mod a;\n", "src/a.rs": "mod inner;\nuse inner::X;\n"}, "", ""},
		{"extern crate self", map[string]string{"src/lib.rs": "extern crate self as me;\n"}, "", ""},
		{"local enum glob", map[string]string{"src/lib.rs": "enum Kind { A }\nuse Kind::*;\n"}, "", ""},
		{"pub enum in module", map[string]string{"src/lib.rs": "mod m { pub enum Kind { A } use Kind::A; }\n"}, "", ""},
		{"enum scoped to module", map[string]string{"src/lib.rs": "mod m { enum Kind { A } }\nuse Kind::A;\n"}, "Kind", ""},
		{"fn local external use", map[string]string{"src/lib.rs": "fn f() { use serde_json::Value; }\n"}, "serde_json", ""},
		{"test fn local use", map[string]string{"src/lib.rs": "#[test]\nfn t() { use tempfile::tempdir; }\n"}, "", "tempfile"},
		{"fn local use of module", map[string]string{"src/lib.rs": "mod util;\nfn f() { use util::X; }\n"}, "", ""},
		{"fn local enum glob", map[string]string{"src/lib.rs": "fn f() { enum Kind { A } use Kind::*; }\n"}, "", ""},
		{"chained use alias", map[string]string{"src/lib.rs": "use foo as bar;\nuse bar::X;\n"}, "foo", ""},
		{"macro shared by path", map[string]string{"src/lib.rs": "macro_rules! kind { () => {}; }\npub(crate) use kind;\n"}, "", ""},
		{"macro renamed in a module", map[string]string{"src/lib.rs": "mod m {\n    macro_rules! kind { () => {}; }\n    pub(crate) use kind as other;\n}\n"}, "", ""},
		{"macro of the parent file", map[string]string{"src/lib.rs": "macro_rules! kind { () => {}; }\nmod a;\n", "src/a.rs": "pub(crate) use {kind, serde};\n"}, "serde", ""},
		{"crate with the name of a macro", map[string]string{"src/lib.rs": "macro_rules! kind { () => {}; }\nuse kind::Thing;\nuse ::kind as other;\n"}, "kind", ""},
	}
	for _, c := range cases {
		tree := map[string]*FileFacts{}
		for file, src := range c.files {
			tree[file] = mustParse(t, file, src)
		}
		got := importsFor(tree)
		if p := strings.Join(got.production, ","); p != c.production {
			t.Errorf("%s: production = %q, want %q", c.name, p, c.production)
		}
		if p := strings.Join(got.test, ","); p != c.test {
			t.Errorf("%s: test = %q, want %q", c.name, p, c.test)
		}
	}
}

func TestImportsForSuperGlob(t *testing.T) {
	cases := []struct {
		name       string
		files      map[string]string
		production string
		test       string
	}{
		{"enum from parent file", map[string]string{"src/lib.rs": "enum Role { A }\n#[cfg(test)]\n#[path = \"lib_tests.rs\"]\nmod tests;\n", "src/lib_tests.rs": "use super::*;\n#[test]\nfn t() { use Role::A; }\n"}, "", ""},
		{"enum without glob", map[string]string{"src/lib.rs": "enum Role { A }\nmod a;\n", "src/a.rs": "use Role::A;\n"}, "Role", ""},
		{"inline module", map[string]string{"src/lib.rs": "enum Role { A }\nmod m { use super::*; use Role::A; }\n"}, "", ""},
		{"parent import", map[string]string{"src/lib.rs": "use serde::de;\nmod a;\n", "src/a.rs": "use super::*;\nuse de::Visitor;\n"}, "serde", ""},
		{"chained globs", map[string]string{"src/lib.rs": "enum Role { A }\nmod a;\n", "src/a.rs": "use super::*;\nmod b;\n", "src/a/b.rs": "use super::*;\nuse Role::A;\n"}, "", ""},
		{"grandparent glob", map[string]string{"src/lib.rs": "enum Role { A }\nmod a { mod b { use super::super::*; use Role::A; } }\n"}, "", ""},
		{"glob past the crate root", map[string]string{"src/lib.rs": "use super::*;\nuse Role::A;\n"}, "Role", ""},
	}
	for _, c := range cases {
		read, exists := memFS(c.files)
		tree, err := LoadCrate("src/lib.rs", read, exists)
		if err != nil {
			t.Fatalf("%s: %v", c.name, err)
		}
		got := importsFor(tree)
		if p := strings.Join(got.production, ","); p != c.production {
			t.Errorf("%s: production = %q, want %q", c.name, p, c.production)
		}
		if p := strings.Join(got.test, ","); p != c.test {
			t.Errorf("%s: test = %q, want %q", c.name, p, c.test)
		}
	}
}

func TestOwnershipAndExistingClaimsFail(t *testing.T) {
	tree := map[string]*FileFacts{"src/shared.rs": {}}
	owners := map[string]sourceOwner{}
	if err := claimSources(owners, "first", false, tree); err != nil {
		t.Fatal(err)
	}
	if err := claimSources(owners, "second", false, tree); err == nil || !strings.Contains(err.Error(), "both first and second") {
		t.Errorf("duplicate ownership = %v", err)
	}
	for _, tc := range []struct {
		first, second bool
		fail          bool
	}{
		{first: true, second: true},
		{first: true, second: false, fail: true},
		{first: false, second: true, fail: true},
	} {
		shared := map[string]sourceOwner{}
		if err := claimSources(shared, "first", tc.first, tree); err != nil {
			t.Fatal(err)
		}
		err := claimSources(shared, "second", tc.second, tree)
		if tc.fail && (err == nil || !strings.Contains(err.Error(), "both first and second")) {
			t.Errorf("shared=%v,%v ownership = %v", tc.first, tc.second, err)
		}
		if !tc.fail && err != nil {
			t.Errorf("shared=%v,%v ownership = %v", tc.first, tc.second, err)
		}
		if got := shared["src/shared.rs"].name; got != "first" {
			t.Errorf("shared=%v,%v owner = %q, want first", tc.first, tc.second, got)
		}
	}
	f := rule.EmptyFile("BUILD.bazel", "pkg")
	f.Rules = append(f.Rules, rule.NewRule("filegroup", "collision"))
	generated := []*rule.Rule{rule.NewRule(libraryKind, "collision")}
	if err := common.CheckClaims(f, nil, generatedClaims("pkg", generated)); err == nil || !strings.Contains(err.Error(), "existing filegroup") {
		t.Errorf("existing collision = %v", err)
	}
	if err := common.CheckClaims(nil, []*rule.Rule{rule.NewRule("py_library", "collision")}, generatedClaims("pkg", generated)); err == nil {
		t.Error("other-language collision accepted")
	}
	if err := common.CheckClaims(nil, nil, generatedClaims("pkg", generated)); err != nil {
		t.Errorf("unique generated target rejected: %v", err)
	}
	unit, integration := rule.NewRule(testKind, "app_test"), rule.NewRule(testKind, "app_test")
	unit.SetAttr("crate", ":app")
	integration.SetAttr("crate_root", "tests/app.rs")
	err := common.CheckClaims(nil, nil, generatedClaims("pkg", []*rule.Rule{unit, integration}))
	if err == nil || !strings.Contains(err.Error(), "claimed by unit tests of :app, pkg/tests/app.rs") {
		t.Errorf("test name collision = %v", err)
	}
}

func resolverIndex(lang *rustLang, entries ...struct {
	pkg  string
	name string
},
) *resolve.RuleIndex {
	var files []*rule.File
	for _, entry := range entries {
		r := rule.NewRule(libraryKind, entry.name)
		r.SetAttr("crate_name", entry.name)
		f := rule.EmptyFile(filepath.Join(entry.pkg, "BUILD.bazel"), entry.pkg)
		f.Rules = append(f.Rules, r)
		files = append(files, f)
	}
	return fileIndex(lang, files...)
}

func fileIndex(lang *rustLang, files ...*rule.File) *resolve.RuleIndex {
	index := resolve.NewRuleIndex(func(r *rule.Rule, _ string) resolve.Resolver {
		if _, ok := rustKinds[r.Kind()]; ok {
			return lang
		}
		return nil
	})
	for _, f := range files {
		for _, r := range f.Rules {
			index.AddRule(config.New(), r, f)
		}
	}
	index.Finish()
	return index
}

func TestResolveBranches(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l,
		struct{ pkg, name string }{"lib/b", "b"},
		struct{ pkg, name string }{"lib/a", "a"},
	)
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(binaryKind, "app")
	l.Resolve(cfg, index, nil, r, targetImports{production: []string{"b", "a"}}, label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//lib/a,//lib/b" {
		t.Errorf("resolved deps = %q", got)
	}

	self := rule.NewRule(libraryKind, "a")
	l.Resolve(cfg, index, nil, self, targetImports{production: []string{"a"}}, label.New("", "lib/a", "a"))
	if self.Attr("deps") != nil {
		t.Errorf("self dependency was emitted: %v", self.AttrStrings("deps"))
	}

	ignored := &common.IgnoreEntry{Value: "missing"}
	cfg.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{ignored}}
	l.Resolve(cfg, index, nil, rule.NewRule(binaryKind, "ignored"), targetImports{production: []string{"missing"}}, label.New("", "app", "ignored"))
	if !ignored.Used() {
		t.Error("exact ignore was not consumed")
	}

	l.Resolve(cfg, index, nil, rule.NewRule(binaryKind, "unknown"), targetImports{production: []string{"unknown"}}, label.New("", "app", "unknown"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "unresolved import") || !strings.Contains(l.errors[0].Message, `or add "# gazelle:dx_ignore_import rust unknown" to app/BUILD.bazel`) {
		t.Errorf("unresolved errors = %v", l.errors)
	}
}

func TestResolveExactMappingForTestImports(t *testing.T) {
	from := label.New("", "app/tests", "app_test")
	imports := targetImports{test: []string{"serde", "serde_json"}}

	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, []rule.Directive{
		{Key: "resolve", Value: "rust serde @crates//:serde"},
		{Key: "resolve", Value: "rust serde_json @crates//:serde_json"},
	})
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(testKind, "app_test")
	r.SetAttr("deps", []string{"//cli/cli:dx_cli"})
	l.Resolve(cfg, resolverIndex(l), nil, r, imports, from)
	if len(l.errors) != 0 {
		t.Fatalf("mapped test imports failed: %v", l.errors)
	}
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//cli/cli:dx_cli,@crates//:serde,@crates//:serde_json" {
		t.Errorf("resolved deps = %q", got)
	}

	unmapped := &rustLang{}
	bare := fixture.ResolverConfig(t, nil)
	bare.Exts[languageName] = &rustConfig{}
	unmapped.Resolve(bare, resolverIndex(unmapped), nil, rule.NewRule(testKind, "app_test"), targetImports{test: []string{"serde"}}, from)
	if len(unmapped.errors) != 1 || !strings.Contains(unmapped.errors[0].Message, `unresolved import "serde"`) {
		t.Errorf("unmapped errors = %v", unmapped.errors)
	}
}

func TestResolveRenamedImports(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"crates/api", "api"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	from := label.New("", "app", "app")
	renames := map[string]string{"apiv": "api"}

	r := rule.NewRule(libraryKind, "app")
	r.SetAttr("aliases", cargoCall("aliases", false))
	l.Resolve(cfg, index, nil, r, targetImports{production: []string{"apiv"}, renames: renames}, from)
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//crates/api" {
		t.Errorf("deps = %q", got)
	}
	text := bzl.FormatString(r.Attr("aliases"))
	if !strings.Contains(text, `"//crates/api": "apiv"`) || !strings.Contains(text, "|") {
		t.Errorf("aliases = %s", text)
	}

	bare := rule.NewRule(libraryKind, "bare")
	l.Resolve(cfg, index, nil, bare, targetImports{mirrorPaths: []string{"apiv"}, renames: renames}, from)
	if got := bzl.FormatString(bare.Attr("aliases")); !strings.Contains(got, `"//crates/api": "apiv"`) || strings.Contains(got, "|") {
		t.Errorf("mirror aliases = %s", got)
	}

	plain := rule.NewRule(libraryKind, "plain")
	l.Resolve(cfg, index, nil, plain, targetImports{production: []string{"api"}}, from)
	if plain.Attr("aliases") != nil {
		t.Errorf("unrenamed import set aliases")
	}
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}

	conflict := rule.NewRule(libraryKind, "conflict")
	l.Resolve(cfg, index, nil, conflict, targetImports{production: []string{"one", "two"}, renames: map[string]string{"one": "api", "two": "api"}}, from)
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "conflicting aliases") {
		t.Errorf("conflict errors = %v", l.errors)
	}

	l.errors = nil
	missing := rule.NewRule(libraryKind, "missing")
	l.Resolve(cfg, index, nil, missing, targetImports{production: []string{"gone"}, renames: map[string]string{"gone": "nowhere"}}, from)
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, `renamed package crate "nowhere"`) {
		t.Errorf("unresolved errors = %v", l.errors)
	}

	l.errors = nil
	ocfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust apiv //other:x"}})
	ocfg.Exts[languageName] = &rustConfig{}
	over := rule.NewRule(libraryKind, "over")
	l.Resolve(ocfg, index, nil, over, targetImports{production: []string{"apiv"}, renames: renames}, from)
	if got := strings.Join(over.AttrStrings("deps"), ","); got != "//other:x" || over.Attr("aliases") != nil || len(l.errors) != 0 {
		t.Errorf("override deps=%q aliases=%v errors=%v", got, over.Attr("aliases"), l.errors)
	}
}

func TestAliasesUnionExpr(t *testing.T) {
	e := aliasesUnionExpr{extra: map[string]string{"//b": "y", "//a": "x"}}
	if got := bzl.FormatString(e.BzlExpr()); !strings.Contains(got, `"//a": "x"`) || strings.Index(got, `"//a": "x"`) > strings.Index(got, `"//b": "y"`) {
		t.Errorf("nil base = %s", got)
	}
	if first, second := bzl.FormatString(e.Merge(nil)), bzl.FormatString(e.Merge(e.BzlExpr())); first != second {
		t.Errorf("Merge not idempotent: %s vs %s", first, second)
	}
}

func TestLocalCargoImportsRenames(t *testing.T) {
	m := &cargoManifest{
		normalDeps: map[string]cargoDependency{"apiv": {label: "api", depPath: "../api", renamed: true, crate: "api_core"}, "json": {external: true, label: "serde_json", renamed: true}, "same": {label: "same", depPath: "../s", crate: "same"}},
		devDeps:    map[string]cargoDependency{"devv": {label: "d", depPath: "../d", renamed: true, crate: "d"}, "devr": {label: "d2", depPath: "../d2", renamed: true, crate: "d2x"}},
		buildDeps:  map[string]cargoDependency{"bld": {label: "b", depPath: "../b", renamed: true, crate: "b2"}},
	}
	cfg := config.New()
	got := localCargoImports(cfg, m, targetImports{production: []string{"apiv", "json", "devr"}, test: []string{"devr"}}, true)
	if got.renames["apiv"] != "api_core" || got.renames["devr"] != "d2x" || got.renames["same"] != "" || got.renames["json"] != "" {
		t.Errorf("renames = %v", got.renames)
	}
	ex := localCargoExampleImports(cfg, m, targetImports{production: []string{"apiv", "devr"}})
	if ex.renames["apiv"] != "api_core" || ex.renames["devr"] != "d2x" {
		t.Errorf("example renames = %v", ex.renames)
	}
	build := localCargoBuildImports(cfg, m, targetImports{production: []string{"bld"}, test: []string{"bld"}})
	if build.renames["bld"] != "b2" {
		t.Errorf("build renames = %v", build.renames)
	}
}

func TestResolveProviderCrates(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "api/Cargo.toml", "[package]\nname = \"api\"\n[lib]\nname = \"api_core\"\n")
	fixture.Write(t, root, "app/Cargo.toml", "[package]\nname = \"app\"\n")
	m, err := parseCargoManifest("app/Cargo.toml", []byte("[package]\nname = \"app\"\n[dependencies]\napiv = { path = \"../api\", package = \"api\" }\nmissing = { path = \"../nope\", package = \"nope-pkg\" }\nescape = { path = \"../../..\", package = \"esc\" }\nplain = { path = \"../plain\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	l := &rustLang{}
	if resolveErr := l.resolveProviderCrates(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Rel: "app"}, m); resolveErr != nil {
		t.Fatal(resolveErr)
	}
	for key, want := range map[string]string{"apiv": "api_core", "missing": "nope_pkg", "escape": "esc", "plain": "plain"} {
		if got := m.normalDeps[key].crate; got != want {
			t.Errorf("%s crate = %q, want %q", key, got, want)
		}
	}
}

func TestBuiltinRunfilesImport(t *testing.T) {
	cfg := &config.Config{}
	bare := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{}, devDeps: map[string]cargoDependency{}}
	if err := validateCargoImports(cfg, bare, libraryKind, targetImports{production: []string{"runfiles"}}); err != nil {
		t.Errorf("builtin runfiles rejected in library: %v", err)
	}
	if err := validateCargoImports(cfg, bare, testKind, targetImports{test: []string{"runfiles"}}); err != nil {
		t.Errorf("builtin runfiles rejected in test: %v", err)
	}
	if err := validateExampleImports(cfg, bare, targetImports{production: []string{"runfiles"}}); err != nil {
		t.Errorf("builtin runfiles rejected in example: %v", err)
	}
	imports := targetImports{production: []string{"runfiles"}, test: []string{"runfiles"}}
	if got := localCargoImports(cfg, bare, imports, true); strings.Join(got.production, ",") != "runfiles" || strings.Join(got.test, ",") != "runfiles" {
		t.Errorf("local imports = %v / %v, want runfiles kept", got.production, got.test)
	}
	if got := localCargoExampleImports(cfg, bare, imports); strings.Join(got.production, ",") != "runfiles" {
		t.Errorf("example imports = %v, want runfiles kept", got.production)
	}

	declared := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{"runfiles": {external: true}}, devDeps: map[string]cargoDependency{}}
	if err := validateCargoImports(cfg, declared, libraryKind, targetImports{production: []string{"runfiles"}}); err != nil {
		t.Errorf("declared runfiles rejected: %v", err)
	}
	if got := localCargoImports(cfg, declared, imports, true); len(got.production)+len(got.test) != 0 {
		t.Errorf("declared external runfiles became local: %v / %v", got.production, got.test)
	}

	l := &rustLang{}
	newCfg := func() *config.Config {
		c := fixture.ResolverConfig(t, nil)
		c.Exts[languageName] = &rustConfig{}
		return c
	}
	empty := resolverIndex(l)
	app := rule.NewRule(binaryKind, "app")
	l.Resolve(newCfg(), empty, nil, app, targetImports{production: []string{"runfiles"}}, label.New("", "app", "app"))
	if got := strings.Join(app.AttrStrings("deps"), ","); got != "@rules_dx//rust:runfiles" {
		t.Errorf("builtin deps = %q, want @rules_dx//rust:runfiles", got)
	}

	local := resolverIndex(l, struct{ pkg, name string }{"lib/runfiles", "runfiles"})
	won := rule.NewRule(binaryKind, "won")
	l.Resolve(newCfg(), local, nil, won, targetImports{production: []string{"runfiles"}}, label.New("", "app", "won"))
	if got := strings.Join(won.AttrStrings("deps"), ","); got != "//lib/runfiles" {
		t.Errorf("local deps = %q, want //lib/runfiles", got)
	}

	ignoring := newCfg()
	ignored := &common.IgnoreEntry{Value: "runfiles"}
	ignoring.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{ignored}}
	skipped := rule.NewRule(binaryKind, "skipped")
	l.Resolve(ignoring, empty, nil, skipped, targetImports{production: []string{"runfiles"}}, label.New("", "app", "skipped"))
	if skipped.Attr("deps") != nil || !ignored.Used() {
		t.Errorf("ignored runfiles = deps:%v used:%v", skipped.Attr("deps"), ignored.Used())
	}
	if len(l.errors) != 0 {
		t.Errorf("builtin runfiles errors = %v", l.errors)
	}
}

func TestBuiltinProstImports(t *testing.T) {
	newCfg := func(t *testing.T, repoName string, apparent map[string]string, directives []rule.Directive) *config.Config {
		t.Helper()
		c := fixture.ResolverConfig(t, directives)
		c.RepoName = repoName
		c.ModuleToApparentName = func(m string) string { return apparent[m] }
		c.Exts[languageName] = &rustConfig{}
		return c
	}
	resolveDeps := func(t *testing.T, l *rustLang, c *config.Config, ix *resolve.RuleIndex, name string) string {
		t.Helper()
		r := rule.NewRule(libraryKind, "app")
		l.Resolve(c, ix, nil, r, targetImports{production: []string{name}}, label.New(c.RepoName, "app", "app"))
		return strings.Join(r.AttrStrings("deps"), ",")
	}
	bare := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{}, devDeps: map[string]cargoDependency{}}

	t.Run("dependency", func(t *testing.T) {
		l := &rustLang{}
		for _, name := range []string{"prost", "prost_types", "tonic", "tokio", "tokio_stream"} {
			c := newCfg(t, "", nil, nil)
			if err := validateCargoImports(c, bare, libraryKind, targetImports{production: []string{name}}); err != nil {
				t.Errorf("builtin %s rejected: %v", name, err)
			}
			if got, want := resolveDeps(t, l, c, resolverIndex(l), name), "@rules_dx//rust:"+name; got != want {
				t.Errorf("%s deps = %q, want %q", name, got, want)
			}
		}
		if len(l.errors) != 0 {
			t.Errorf("errors = %v", l.errors)
		}
	})
	t.Run("inside rules_dx", func(t *testing.T) {
		l := &rustLang{}
		c := newCfg(t, "rules_dx", nil, nil)
		if got := resolveDeps(t, l, c, resolverIndex(l), "prost"); got != "//rust:prost" {
			t.Errorf("deps = %q, want //rust:prost", got)
		}
	})
	t.Run("repo_name", func(t *testing.T) {
		l := &rustLang{}
		c := newCfg(t, "", map[string]string{"rules_dx": "dx"}, nil)
		if got := resolveDeps(t, l, c, resolverIndex(l), "prost"); got != "@dx//rust:prost" {
			t.Errorf("deps = %q, want @dx//rust:prost", got)
		}
	})
	t.Run("directive wins", func(t *testing.T) {
		l := &rustLang{}
		c := newCfg(t, "", nil, []rule.Directive{{Key: "resolve", Value: "rust prost @crates//:prost"}})
		if got := resolveDeps(t, l, c, resolverIndex(l), "prost"); got != "@crates//:prost" {
			t.Errorf("deps = %q, want @crates//:prost", got)
		}
	})
	t.Run("local crate wins", func(t *testing.T) {
		l := &rustLang{}
		c := newCfg(t, "", nil, nil)
		ix := resolverIndex(l, struct{ pkg, name string }{"lib/prost", "prost"})
		if got := resolveDeps(t, l, c, ix, "prost"); got != "//lib/prost" {
			t.Errorf("deps = %q, want //lib/prost", got)
		}
	})
	t.Run("cargo declared", func(t *testing.T) {
		c := newCfg(t, "", nil, nil)
		declared := &cargoManifest{packageName: "app", normalDeps: map[string]cargoDependency{"prost": {external: true}}, devDeps: map[string]cargoDependency{}}
		if got := localCargoImports(c, declared, targetImports{production: []string{"prost"}}, true); len(got.production) != 0 {
			t.Errorf("declared external prost became local: %v", got.production)
		}
	})
}

func TestResolveAndroidCfgPathDepSelect(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"lib/droid", "droid"}, struct{ pkg, name string }{"lib/plain", "plain"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(libraryKind, "app")
	imports := targetImports{
		production: []string{"droid", "plain"},
		gated:      map[string]bool{"droid": true, "plain": false},
	}
	l.Resolve(cfg, index, nil, r, imports, label.New("", "app", "app"))
	got := bzl.FormatString(r.Attr("deps"))
	for _, want := range []string{`"//lib/plain"`, "select(", `"@platforms//os:android": ["//lib/droid"]`, `"//conditions:default": []`} {
		if !strings.Contains(got, want) {
			t.Errorf("deps = %s, missing %s", got, want)
		}
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v", l.errors)
	}
}

func TestDepsConcatSelectMergeIsStable(t *testing.T) {
	src := depsConcatExpr{extra: []string{"//a"}, android: []string{"//droid"}}
	first := src.Merge(nil)
	second := src.Merge(first)
	if a, b := bzl.FormatString(first), bzl.FormatString(second); a != b {
		t.Errorf("merge not stable:\n%s\n%s", a, b)
	}
}

func TestResolveWindowsCfgPathDepSelect(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"lib/win", "win"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(libraryKind, "app")
	imports := targetImports{
		production: []string{"win"},
		gated:      map[string]bool{"win": true},
		gateTarget: map[string]string{"win": "@platforms//os:windows"},
	}
	l.Resolve(cfg, index, nil, r, imports, label.New("", "app", "app"))
	got := bzl.FormatString(r.Attr("deps"))
	for _, want := range []string{"select(", `"@platforms//os:windows": ["//lib/win"]`, `"//conditions:default": []`} {
		if !strings.Contains(got, want) {
			t.Errorf("deps = %s, missing %s", got, want)
		}
	}
}

func TestResolveCpuCfgPathDepNamesRulesDxAsTheModuleDoes(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"lib/wide", "wide"})
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	cfg.ModuleToApparentName = func(module string) string { return map[string]string{"rules_dx": "dx"}[module] }
	var imports targetImports
	imports.production = []string{"wide"}
	noteGate(&imports, "wide", cargoDependency{cfgs: `cfg(any(windows, all(target_os = "linux", target_arch = "x86_64")))`})
	r := rule.NewRule(libraryKind, "app")
	l.Resolve(cfg, index, nil, r, imports, label.New("", "app", "app"))
	got := bzl.FormatString(r.Attr("deps"))
	for _, want := range []string{`"@platforms//os:windows": ["//lib/wide"]`, `"@dx//platforms:is_linux_x86_64": ["//lib/wide"]`, `"//conditions:default": []`} {
		if !strings.Contains(got, want) {
			t.Errorf("deps = %s, missing %s", got, want)
		}
	}
}

func TestDepsMergeKeepsHandCrateDepsCall(t *testing.T) {
	src := depsConcatExpr{extra: []string{":dx_preset"}}
	dst := allCrateDepsFileExpr(":dx_preset", ":hand")
	merged := src.Merge(dst)
	if splitDeps(nil, merged).call == nil {
		t.Fatalf("merged deps lost the all_crate_deps call")
	}
	if got := tailStrings(t, merged); strings.Join(got, "\x00") != ":dx_preset\x00:hand" {
		t.Errorf("merged tail = %q", got)
	}
	if again := src.Merge(merged); bzl.FormatString(again) != bzl.FormatString(merged) {
		t.Errorf("merge not idempotent")
	}
}

func TestWithoutExcludedDropsUnlistedSubdirs(t *testing.T) {
	files := []string{"pkg/src/lib.rs", "pkg/tests/fake.rs", "pkg/main.rs"}
	got := withoutExcluded(files, language.GenerateArgs{Rel: "pkg", Subdirs: []string{"src"}})
	if want := []string{"pkg/src/lib.rs", "pkg/main.rs"}; !reflect.DeepEqual(got, want) {
		t.Fatalf("withoutExcluded = %v, want %v", got, want)
	}
	want := []string{"pkg/main.rs"}
	if kept := withoutExcluded(files, language.GenerateArgs{Rel: "pkg"}); !reflect.DeepEqual(kept, want) {
		t.Fatalf("nil Subdirs = %v, want %v", kept, want)
	}
	onlyExcluded := []string{"pkg/tests/fake.rs", "pkg/lib.rs"}
	if kept := withoutExcluded(onlyExcluded, language.GenerateArgs{Rel: "pkg", Subdirs: []string{}}); !reflect.DeepEqual(kept, []string{"pkg/lib.rs"}) {
		t.Fatalf("only excluded subdir = %v", kept)
	}
}

func TestCargoExternalCrateSkipsResolveMapping(t *testing.T) {
	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust tempfile @crates//:tempfile"}})
	manifest := &cargoManifest{
		packageName: "scratch",
		normalDeps:  map[string]cargoDependency{"tempfile": {external: true, label: "tempfile"}},
		devDeps:     map[string]cargoDependency{},
	}
	got := localCargoImports(cfg, manifest, targetImports{production: []string{"tempfile"}, test: []string{"tempfile"}}, true)
	if len(got.production) != 0 || len(got.test) != 0 {
		t.Errorf("local imports = %+v, want the Cargo crate left to all_crate_deps", got)
	}
}

func TestDropListedCrates(t *testing.T) {
	manifest := &cargoManifest{
		normalDeps: map[string]cargoDependency{"serde_json": {external: true, label: "serde_json"}, "quick_xml": {external: true, label: "quick-xml"}},
		devDeps:    map[string]cargoDependency{"tempfile": {external: true, label: "tempfile"}},
	}
	used := map[string]bool{"serde_json": true, "quick_xml": true, "tempfile": true, "dx_testing": true}
	dropListedCrates(used, nil, rule.ExprFromValue([]string{":dx_testing", "@crates//:serde_json", "@crates//:quick-xml"}), manifest, hubCrates{})
	if strings.Join(slices.Sorted(maps.Keys(used)), ",") != "dx_testing,tempfile" {
		t.Errorf("used = %v, want the listed crates dropped", slices.Sorted(maps.Keys(used)))
	}
	dropListedCrates(used, nil, nil, manifest, hubCrates{})
	if len(used) != 2 {
		t.Errorf("used = %v, want no change without deps", slices.Sorted(maps.Keys(used)))
	}
	dropListedCrates(used, nil, rule.ExprFromValue([]string{"@crates//tempfile"}), manifest, hubCrates{})
	if strings.Join(slices.Sorted(maps.Keys(used)), ",") != "dx_testing" {
		t.Errorf("used = %v, want the package-form hub label dropped", slices.Sorted(maps.Keys(used)))
	}
	libName := &cargoManifest{normalDeps: map[string]cargoDependency{"md_5": {external: true, label: "md-5"}}}
	used = map[string]bool{"md5": true}
	dropListedCrates(used, nil, rule.ExprFromValue([]string{"@crates//md-5"}), libName, hubCrates{})
	if len(used) != 0 {
		t.Errorf("used = %v, want the crate imported under its lib name dropped", slices.Sorted(maps.Keys(used)))
	}
}

func unversioned(manifest *cargoManifest) lockedCrates {
	locked := lockedCrates{}
	for _, deps := range []map[string]cargoDependency{manifest.normalDeps, manifest.devDeps} {
		for _, dep := range deps {
			if dep.external {
				locked[dep.label] = []lockedCrate{{}}
			}
		}
	}
	return locked
}

func TestHubCratesOwnManifestLabels(t *testing.T) {
	owned := manifestHubCrates([]string{"crates", "old"}, &cargoManifest{
		normalDeps: map[string]cargoDependency{"rand": {external: true, label: "rand"}, "dx_local": {label: "dx_local"}},
		devDeps:    map[string]cargoDependency{"tempfile": {external: true, label: "tempfile"}},
		buildDeps:  map[string]cargoDependency{"cc": {external: true, label: "cc"}},
	})
	cases := map[string]bool{
		"@crates//rand":                true,
		"@crates//:rand":               true,
		"@crates//rand-0.8.5":          true,
		"@crates//rand-0.8.5+wasi-0.2": true,
		"@crates//tempfile":            true,
		"@crates//cc":                  true,
		"@crates//rand_core":           false,
		"@crates//rand-core":           false,
		"@crates//dx_local":            false,
		"@old//rand":                   true,
		"@other//rand":                 false,
		"//tools:rand":                 false,
		"@crates//rand-0.8":            false,
	}
	for label, want := range cases {
		if got := owned.owns(label); got != want {
			t.Errorf("owns(%q) = %v, want %v", label, got, want)
		}
	}
	got := owned.without([]string{"//tools:helper", "@crates//rand", "@crates//serde", "@other//rand"})
	if strings.Join(got, ",") != "//tools:helper,@crates//serde,@other//rand" {
		t.Errorf("without = %v", got)
	}
}

func TestLockedCrateLabels(t *testing.T) {
	lock := &cargoLock{Package: []cargoLockPackage{
		{Name: "rand", Source: "registry+https://github.com/rust-lang/crates.io-index"},
		{Name: "app", Dependencies: []string{"rand 0.8.5", "rand 0.9.1", "serde", "git_dep 1.0.0 (git+https://example.com/x)", "git_dep 2.0.0"}},
	}}
	locked := lock.dependenciesOf("app")
	if lock.dependenciesOf("missing") != nil {
		t.Error("dependenciesOf(missing) returned crates")
	}
	cases := []struct {
		dep  cargoDependency
		want string
	}{
		{cargoDependency{label: "rand", version: "0.8"}, "@crates//rand-0.8.5"},
		{cargoDependency{label: "rand", version: "^0.9"}, "@crates//rand-0.9.1"},
		{cargoDependency{label: "rand", version: ">=0.8"}, ""},
		{cargoDependency{label: "rand", version: "0.7"}, ""},
		{cargoDependency{label: "serde", version: "1"}, "@crates//serde"},
		{cargoDependency{label: "git_dep", version: "1"}, ""},
		{cargoDependency{label: "git_dep", version: "2"}, "@crates//git_dep-2.0.0"},
		{cargoDependency{label: "absent", version: "1"}, ""},
	}
	for _, tc := range cases {
		got, ok := locked.label("crates", tc.dep)
		if got != tc.want || ok != (tc.want != "") {
			t.Errorf("label(%s %s) = %q, %v, want %q", tc.dep.label, tc.dep.version, got, ok, tc.want)
		}
	}
	manifest := &cargoManifest{
		normalDeps: map[string]cargoDependency{"rand": {external: true, label: "rand", version: "0.9"}, "git_dep": {external: true, label: "git_dep", version: "1"}},
		devDeps:    map[string]cargoDependency{},
	}
	if got := exactCrateLabels(manifest, false, map[string]bool{"rand": true}, nil, "crates", locked, false); !reflect.DeepEqual(got, map[string]string{"@crates//rand-0.9.1": ""}) {
		t.Errorf("multi-version labels = %v", got)
	}
	if got := exactCrateLabels(manifest, false, map[string]bool{"rand": true, "git_dep": true}, nil, "crates", locked, true); got != nil {
		t.Errorf("unresolved lock labels = %v, want all_crate_deps", got)
	}
	if got := exactCrateLabels(manifest, false, map[string]bool{"rand": true}, nil, "crates", nil, false); got != nil {
		t.Errorf("missing lock labels = %v, want all_crate_deps", got)
	}
}

func TestLockedCrateLabelUsesBareAliasWhenMembersAgree(t *testing.T) {
	lock := &cargoLock{Package: []cargoLockPackage{
		{Name: "log", Source: "registry+https://github.com/rust-lang/crates.io-index"},
		{Name: "app", Dependencies: []string{"log 0.4.20", "rand 0.8.5"}},
		{Name: "web", Dependencies: []string{"log 0.4.20", "rand 0.9.1"}},
	}}
	locked := lock.dependenciesOf("app")
	if got, ok := locked.label("crates", cargoDependency{label: "log", version: "0.4"}); !ok || got != "@crates//log" {
		t.Errorf("label(log) = %q, %v, want the bare alias every member agrees on", got, ok)
	}
	if got, ok := locked.label("crates", cargoDependency{label: "rand", version: "0.8"}); !ok || got != "@crates//rand-0.8.5" {
		t.Errorf("label(rand) = %q, %v, want the versioned alias members disagree on", got, ok)
	}
}

func TestCargoDepsMergeDropsStaleHubLabels(t *testing.T) {
	owned := hubCrates{hubs: []string{"crates"}, packages: map[string]bool{"rand": true, "serde": true}}
	old := rule.ExprFromValue([]string{"//tools:helper", "@crates//rand-0.8.5", "@crates//serde", "@other//x"})
	exact := depsConcatExpr{extra: []string{"@crates//rand-0.9.1"}, policy: cargoDeps{owned: owned, dropCall: true}}
	if got := exprString(exact.Merge(old)); got != `["//tools:helper", "@crates//rand-0.9.1", "@other//x"]` {
		t.Errorf("exact merge = %s", got)
	}
	unused := crateDepsCall{call: cargoCall("all_crate_deps", false), external: true, unused: true, owned: owned}
	if got := exprString(unused.Merge(allCrateDepsFileExpr("//x", "@crates//serde"))); got != `all_crate_deps(normal = True) + ["//x"]` {
		t.Errorf("unused merge = %s, want the stale hub label dropped and the hand call kept", got)
	}
	for _, c := range []struct {
		call crateDepsCall
		want bool
	}{
		{crateDepsCall{external: true}, false},
		{crateDepsCall{external: true, unused: true}, false},
		{crateDepsCall{external: true, exact: true}, true},
		{crateDepsCall{}, true},
	} {
		if got := c.call.dropsHandCall(); got != c.want {
			t.Errorf("%+v dropsHandCall = %v, want %v", c.call, got, c.want)
		}
	}
	kept := depsConcatExpr{policy: cargoDeps{owned: owned}}
	if got := exprString(kept.Merge(allCrateDepsFileExpr("@crates//rand"))); got != `all_crate_deps(normal = True)` {
		t.Errorf("kept merge = %s, want the hand call kept", got)
	}
}

func TestCargoDepsMergeKeepsHandGatedSelects(t *testing.T) {
	existing := &bzl.BinaryExpr{
		X:  rule.ExprFromValue([]string{"//x:hand"}),
		Op: "+",
		Y: &bzl.CallExpr{X: &bzl.Ident{Name: "select"}, List: []bzl.Expr{&bzl.DictExpr{List: []*bzl.KeyValueExpr{
			{Key: &bzl.StringExpr{Value: "@platforms//os:windows"}, Value: rule.ExprFromValue([]string{})},
			{Key: &bzl.StringExpr{Value: "//conditions:default"}, Value: rule.ExprFromValue([]string{"//cli/os_sys:dx_os_sys", "//apple:ops"})},
		}}}},
	}
	merged := depsConcatExpr{extra: []string{"//cli/os_sys:dx_os_sys", "//y:gen"}}.Merge(existing)
	got := exprString(merged)
	if !strings.Contains(got, `"//apple:ops"`) || !strings.Contains(got, "select(") {
		t.Errorf("deps merge = %s, want the hand select kept", got)
	}
	if strings.Count(got, "//cli/os_sys:dx_os_sys") != 1 {
		t.Errorf("deps merge = %s, want the gated label only inside the select", got)
	}
	if !strings.Contains(got, `"//y:gen"`) || !strings.Contains(got, `"//x:hand"`) {
		t.Errorf("deps merge = %s, want generated and hand labels kept", got)
	}
}

func TestDepsMergeMatchesWrittenLabels(t *testing.T) {
	const (
		written = "[\n    # Needed at run time.\n    \"//c/d:d\",\n    \"@//a/b:x\",  # keep\n]"
		gated   = `select({"@platforms//os:linux": ["@@//c/d:d"], "//conditions:default": []})`
	)
	from := label.New("workspace", "a/b", "t")
	policy := cargoDeps{from: from}
	concat := depsConcatExpr{extra: []string{"//c/d", ":x"}, policy: policy}
	platform := depsConcatExpr{extra: []string{":x"}, platform: map[string][]string{"@platforms//os:linux": {"//c/d"}}, policy: policy}
	list := common.KeepSelects(from, []string{"//c/d", ":x"})
	for _, tc := range []struct {
		name string
		src  rule.Merger
		hand string
		want string
	}{
		{"concat bare and full", concat, `["x", "//c/d:d"]`, `["//c/d:d", "x"]`},
		{"concat main repository", concat, `["@//a/b:x", "@@//c/d"]`, `["@//a/b:x", "@@//c/d"]`},
		{"concat module name", concat, `["@workspace//a/b:x", "@workspace//c/d"]`, `["@workspace//a/b:x", "@workspace//c/d"]`},
		{"concat comments", concat, written, written},
		{"concat written twice", concat, `[":x", "x", "//c/d", "//c/d:d", "//e", "//e:e"]`, `["//c/d", "//e", ":x"]`},
		{"concat other targets", concat, `["//x", "@c//d", "//c/d:x"]`, `["//c/d", "//c/d:x", "//x", ":x", "@c//d"]`},
		{"concat call", concat, `all_crate_deps() + ["x"]`, `all_crate_deps() + ["//c/d", "x"]`},
		{"concat hand select", concat, `["x"] + ` + gated, `["x"] + ` + gated},
		{"concat hand select only", concat, gated, `[":x"] + ` + gated},
		{"concat label in list and select", concat, `["x", "//c/d:d"] + ` + gated, `["x"] + ` + gated},
		{"platform select", platform, `["x"] + ` + gated, `["x"] + ` + gated},
		{"platform label in list", platform, `["x", "@@//c/d:d"]`, `["x"] + ` + gated},
		{"list bare and full", list, `["x", "//c/d:d"]`, `["x", "//c/d:d"]`},
		{"list comments", list, written, written},
		{"list hand select", list, `["x"] + ` + gated, `["x"] + ` + gated},
		{"list drops unlisted", list, `["//e", "x"]`, `["x", "//c/d"]`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			parse := func(text string) bzl.Expr {
				file, err := bzl.ParseBuild("BUILD.bazel", []byte("x = "+text+"\n"))
				if err != nil {
					t.Fatal(err)
				}
				return common.MustAs[*bzl.AssignExpr](file.Stmt[0]).RHS
			}
			format := func(e bzl.Expr) string { return strings.Join(strings.Fields(exprString(e)), " ") }
			got := format(tc.src.Merge(parse(tc.hand)))
			want := format(parse(tc.want))
			loose := strings.NewReplacer("[ ", "[", ", ]", "]", "{ ", "{", ", }", "}")
			if loose.Replace(got) != loose.Replace(want) {
				t.Errorf("merged to %s, want %s", got, want)
			}
			if again := format(tc.src.Merge(tc.src.Merge(parse(tc.hand)))); again != got {
				t.Errorf("second merge changed %s to %s", got, again)
			}
		})
	}
}

func TestResolvedDepsKeepHandwrittenEntries(t *testing.T) {
	const (
		loaded  = "load(\"//:x.bzl\", \"COMMON\")\n"
		hub     = "load(\"@crates//app:data.bzl\", \"aliases\", \"all_crate_deps\")\n"
		log     = "log = \"0.4\"\n"
		call    = "all_crate_deps(normal = True)"
		win     = `select({"@platforms//os:windows": ["//lib/win"], "//conditions:default": []})`
		written = `select({"@platforms//os:windows": ["@//lib/win"], "//conditions:default": []})`
		hand    = `select({"@platforms//os:windows": ["//hand:x"], "//conditions:default": []})`
		both    = `select({"@platforms//os:windows": ["//hand:x", "@//lib/win"], "//conditions:default": []})`
		kept    = "select({\n    \"@platforms//os:windows\": [\n        \"//hand:x\",  # keep\n    ],\n    \"//conditions:default\": [],\n})"
		bothOne = "select({\n    \"@platforms//os:windows\": [\n        \"//hand:x\",  # keep\n        \"@//lib/win\",\n    ],\n    \"//conditions:default\": [],\n})"
		bothTwo = "select({\n    \"@platforms//os:windows\": [\n        \"//hand:x\",\n        \"@//lib/win\",  # keep\n    ],\n    \"//conditions:default\": [],\n})"
		branch  = "select({\n    \"@platforms//os:windows\": [\"@//lib/win\"],  # keep\n    \"//conditions:default\": [],\n})"
		listed  = "[\n    \"//lib/dep\",\n    \"//lib/win\",  # keep\n]"
	)
	for _, tc := range []struct {
		name, top, crates string
		deps, want        string
	}{
		{"handwritten beside generated", "", "", both, `["//lib/dep"] + ` + written + " + " + hand},
		{"kept beside generated", "", "", bothOne, `["//lib/dep"] + ` + written + " + " + kept},
		{"kept generated label", "", "", bothTwo, `["//lib/dep"] + ` + bothTwo},
		{"kept branch", "", "", branch, `["//lib/dep"] + ` + branch},
		{"kept in the list", "", "", listed, listed},
		{
			"no default", "", "", `select({"@platforms//os:windows": ["//lib/win"], "@platforms//os:linux": ["//hand:x"]})`,
			`["//lib/dep"] + ` + win + ` + select({"@platforms//os:windows": [], "@platforms//os:linux": ["//hand:x"]})`,
		},
		{"parentheses", "", "", `(["//hand:y"]) + (` + both + `)`, `["//hand:y", "//lib/dep"] + ` + written + " + " + hand},
		{"generated only", "", "", win, `["//lib/dep"] + ` + win},
		{"constant", "COMMON = [\"//hand:x\"]\n", "", `COMMON`, `COMMON + ["//lib/dep"] + ` + win},
		{"constant with a generated label", "COMMON = [\"//hand:x\", \"@//lib/win\"]\n", "", `["//hand:y"] + COMMON`, `COMMON + ["//hand:y", "//lib/dep"]`},
		{"constant and select", "COMMON = [\"//hand:x\"]\n", "", `COMMON + ` + both, `COMMON + ["//lib/dep"] + ` + written + " + " + hand},
		{"constant in a select", "WIN = [\"//lib/win\"]\n", "", `select({"@platforms//os:windows": WIN})`, `["//lib/dep"] + select({"@platforms//os:windows": WIN})`},
		{
			"constant in another branch", "LINUX = [\"//hand:x\"]\n", "", `select({"@platforms//os:windows": ["//lib/win"], "@platforms//os:linux": LINUX})`,
			`["//lib/dep"] + ` + win + ` + select({"@platforms//os:windows": [], "@platforms//os:linux": LINUX})`,
		},
		{"kept constant label", "X = \"//hand:x\"\n", "", "[\n    X,  # keep\n]", "[\n    X,  # keep\n] + [\"//lib/dep\"] + " + win},
		{"constant and crates", "COMMON = [\"//hand:x\"]\n", log, `COMMON`, "all_crate_deps(\n    cargo_only = True,\n    normal = True,\n)" + ` + COMMON + ["//lib/dep"] + ` + win},
		{"constant with crates", hub + "COMMON = " + call + " + [\"//hand:x\"]\n", log, `COMMON`, `COMMON + ["//lib/dep"] + ` + win},
		{"loaded constant", loaded, log, `COMMON`, `COMMON`},
		{"loaded constant and crate", loaded, log, `COMMON + ["//hand:y", "@crates//log"]`, `COMMON + ["//hand:y", "@crates//log"]`},
		{"loaded constant and list", loaded, "", `COMMON + ["//hand:y", "//lib/win"]`, `COMMON + ["//hand:y"] + ` + win},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{
				"src/lib.rs": "use dep::a;\n#[cfg(windows)]\nuse win::b;\n",
				"Cargo.toml": "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\ndep = { path = \"../dep\" }\n" +
					tc.crates + "[target.'cfg(windows)'.dependencies]\nwin = { path = \"../win\" }\n",
			}
			if tc.crates != "" {
				files["src/lib.rs"] += "use log::info;\n"
			}
			build := tc.top + "# gazelle:dx_rust_crates_hub crates\n# gazelle:resolve rust dep //lib/dep\n# gazelle:resolve rust win //lib/win\n\n" +
				"rust_library(\n    name = \"app\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    deps = " + tc.deps + ",\n)\n"
			merged := fixture.CheckMergedDeps(t, NewLanguage, files, build, tc.want)
			if strings.HasPrefix(tc.top, hub) && !strings.Contains(merged, `"all_crate_deps"`) {
				t.Errorf("the load of all_crate_deps is gone from\n%s", merged)
			}
		})
	}
}

func TestDepsMergeSecondRunChangesNothing(t *testing.T) {
	random := rand.New(rand.NewPCG(19722, 1))
	labels := []string{"//lib/a", "@//lib/a:a", "//lib/b", "//hand:x", "//hand:y", "//hand:z"}
	list := func(keep bool) string {
		var out strings.Builder
		for _, i := range random.Perm(len(labels))[:random.IntN(4)] {
			out.WriteString("    \"" + labels[i] + "\",")
			if keep && random.IntN(3) == 0 {
				out.WriteString("  # keep")
			}
			out.WriteString("\n")
		}
		return "[\n" + out.String() + "]"
	}
	pieces := []func() string{
		func() string { return list(true) },
		func() string {
			return "select({\n\"//os:windows\": " + list(true) + ",\n\"//os:linux\": " + list(true) + ",\n\"//conditions:default\": [],\n})"
		},
		func() string { return "COMMON" },
		func() string { return "LOADED" },
		func() string { return "all_crate_deps(normal = True)" },
	}
	from := label.New("", "app", "t")
	handwritten := func(e bzl.Expr) []*bzl.StringExpr {
		return slices.DeleteFunc(common.ExprStrings(nil, e), func(item *bzl.StringExpr) bool {
			return !rule.ShouldKeep(item) && !strings.HasPrefix(item.Value, "//hand:")
		})
	}
	for i := range 2000 {
		var parts []string
		for range 1 + random.IntN(3) {
			parts = append(parts, pieces[random.IntN(len(pieces))]())
		}
		text := "COMMON = " + list(false) + "\nx(\n    name = \"t\",\n    deps = " + strings.Join(parts, " + ") + ",\n)\n"
		parse := func(text string) (*rule.File, bzl.Expr) {
			file, err := rule.LoadData("BUILD.bazel", "app", []byte(text))
			if err != nil {
				t.Fatalf("%v in\n%s", err, text)
			}
			return file, file.Rules[0].Attr("deps")
		}
		file, old := parse(text)
		src := depsConcatExpr{extra: []string{"//lib/a"}, platform: map[string][]string{"//os:windows": {"//lib/b"}}, policy: cargoDeps{from: from, file: file}}
		merged := src.Merge(old)
		once := bzl.FormatString(merged)
		if again := bzl.FormatString(src.Merge(merged)); again != once {
			t.Fatalf("case %d: a second run changed\n%s\nto\n%s\nfrom\n%s", i, once, again, text)
		}
		_, original := parse(text)
		left := common.ExprLabels(from, merged)
		if inCommon, _ := common.ReadItems(file, &bzl.Ident{Name: "COMMON"}); strings.Contains(once, "COMMON") {
			maps.Copy(left, labelSet(from, inCommon))
		}
		for _, item := range handwritten(original) {
			if !left[common.CanonicalLabel(from, item.Value)] {
				t.Fatalf("case %d: lost %s from\n%s\nin\n%s", i, item.Value, text, once)
			}
		}
	}
}

func TestResolveDedupesInheritedLabels(t *testing.T) {
	l := &rustLang{}
	index := resolverIndex(l, struct{ pkg, name string }{"c/d", "d"}, struct{ pkg, name string }{"lib/win", "win"})
	for _, tc := range []struct {
		inherited string
		want      string
	}{
		{"x", ":x,//c/d"},
		{"@//a/b:x", ":x,//c/d"},
		{"@@//a/b:x", ":x,//c/d"},
		{"//c/d:d", ":x,//c/d"},
		{"@@//c/d", ":x,//c/d"},
		{"//lib/win:win", ":x,//c/d,//lib/win:win"},
		{"@other//a/b:x", ":x,//c/d,@other//a/b:x"},
	} {
		cfg := fixture.ResolverConfig(t, nil)
		cfg.Exts[languageName] = &rustConfig{}
		r := rule.NewRule(testKind, "t")
		l.Resolve(cfg, index, nil, r, targetImports{
			production:    []string{"d", "win"},
			gated:         map[string]bool{"win": true},
			gateTarget:    map[string]string{"win": "@platforms//os:windows"},
			siblingLib:    "x",
			inheritedDeps: []string{tc.inherited},
		}, label.New("", "a/b", "t"))
		got := map[string]int{}
		bzl.Walk(r.Attr("deps"), func(e bzl.Expr, stack []bzl.Expr) {
			if str, ok := e.(*bzl.StringExpr); ok && !strings.Contains(str.Value, "//os:") && !strings.Contains(str.Value, "conditions") {
				got[str.Value]++
			}
		})
		want := map[string]int{"//lib/win": 1}
		for dep := range strings.SplitSeq(tc.want, ",") {
			want[dep] = 1
		}
		if tc.inherited == "//lib/win:win" {
			delete(want, "//lib/win")
		}
		if !maps.Equal(got, want) {
			t.Errorf("inherited %s: deps = %v, want %v", tc.inherited, got, want)
		}
	}
}

func TestCargoDepsMergeDedupsLocalAlias(t *testing.T) {
	existing := rule.ExprFromValue([]string{"//cli/codegen_shard"})
	got := exprString(depsConcatExpr{extra: []string{":codegen_shard"}, policy: cargoDeps{from: label.New("", "cli/codegen_shard", "x")}}.Merge(existing))
	if got != `["//cli/codegen_shard"]` {
		t.Errorf("deps merge = %s, want only the written label", got)
	}
}

func TestUnindexedProviderNamesTheTargetAsGenerationDoes(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "libs", "tk-encode"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "libs", "tk-encode", "BUILD.bazel"), nil, 0o600); err != nil {
		t.Fatal(err)
	}
	cfg := config.New()
	cfg.RepoRoot = root
	cfg.ValidBuildFileNames = []string{"BUILD.bazel"}

	got, found := unindexedProvider(cfg, "libs/app", "../tk-encode")

	if want := "//libs/tk-encode:tk_encode"; !found || got.String() != want {
		t.Errorf("unindexedProvider = %v, %v, want %s", got, found, want)
	}
}
