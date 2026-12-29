package rust

import (
	"fmt"
	"path/filepath"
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

func TestResolveOverrideAndConflict(t *testing.T) {
	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust rust mapped //mapped:dep"}})
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(binaryKind, "app")
	l.Resolve(cfg, resolverIndex(l), nil, r, targetImports{production: []string{"mapped"}}, label.New("", "app", "app"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//mapped:dep" {
		t.Errorf("override deps = %q", got)
	}
	ignore := &common.IgnoreEntry{Value: "mapped"}
	cfg.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{ignore}}
	l.Resolve(cfg, resolverIndex(l), nil, rule.NewRule(binaryKind, "conflict"), targetImports{production: []string{"mapped"}}, label.New("", "app", "conflict"))
	if !ignore.Used() || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "both") {
		t.Errorf("mapping-ignore conflict = used:%v errors:%v", ignore.Used(), l.errors)
	}
}

func TestResolveAmbiguous(t *testing.T) {
	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	index := resolverIndex(l,
		struct{ pkg, name string }{"one", "same"},
		struct{ pkg, name string }{"two", "same"},
	)
	l.Resolve(cfg, index, nil, rule.NewRule(binaryKind, "app"), targetImports{production: []string{"same"}}, label.New("", "app", "app"))
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "ambiguous") || !strings.Contains(l.errors[0].Message, "//one:same") || !strings.Contains(l.errors[0].Message, "//two:same") {
		t.Errorf("ambiguity = %v", l.errors)
	}
	if len(l.errors) == 1 && !strings.Contains(l.errors[0].Message, `; add "# gazelle:resolve rust same <label>" to app/BUILD.bazel`) {
		t.Errorf("ambiguous error = %q, want the resolve remedy", l.errors[0].Message)
	}
}

func TestResolveDeferred(t *testing.T) {
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	index := func(l *rustLang) *resolve.RuleIndex {
		return resolverIndex(l,
			struct{ pkg, name string }{"libs/one", "one"},
			struct{ pkg, name string }{"a", "twice"},
			struct{ pkg, name string }{"b", "twice"},
		)
	}
	resolveDeferred := func(cfg *config.Config, name string) (*rustLang, *rule.Rule) {
		l := &rustLang{}
		r := rule.NewRule(binaryKind, "app")
		imports := targetImports{production: []string{name}, deferred: map[string]bool{name: true}}
		l.Resolve(cfg, index(l), nil, r, imports, label.New("", "app", "app"))
		return l, r
	}

	l, r := resolveDeferred(cfg, "one")
	if got := strings.Join(r.AttrStrings("deps"), ","); got != "//libs/one" || len(l.errors) != 0 {
		t.Errorf("indexed deferred import deps = %q errors = %v", got, l.errors)
	}
	l, r = resolveDeferred(cfg, "missing")
	if r.Attr("deps") != nil || len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, `unresolved import "missing"; undeclared import: declare it in the crate manifest, add a local rust_library with crate_name "missing"`) {
		t.Errorf("unindexed deferred import deps = %v errors = %v", r.Attr("deps"), l.errors)
	}
	l, _ = resolveDeferred(cfg, "twice")
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "ambiguous") {
		t.Errorf("ambiguous deferred import errors = %v", l.errors)
	}

	ignored := fixture.ResolverConfig(t, nil)
	ignore := &common.IgnoreEntry{Value: "one"}
	ignored.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{ignore}}
	l, r = resolveDeferred(ignored, "one")
	if r.Attr("deps") != nil || len(l.errors) != 0 || !ignore.Used() {
		t.Errorf("ignored deferred import deps = %v errors = %v used = %v", r.Attr("deps"), l.errors, ignore.Used())
	}
}

func TestOverrideNilConfig(t *testing.T) {
	if _, ok := peekOverride(nil, "anything"); ok {
		t.Error("peekOverride(nil, ...) = ok, want not ok")
	}
}

func TestResolveScriptDepEdge(t *testing.T) {
	l := &rustLang{}
	cfg := fixture.ResolverConfig(t, nil)
	cfg.Exts[languageName] = &rustConfig{}
	r := rule.NewRule(libraryKind, "scripted_lib")
	l.Resolve(cfg, resolverIndex(l), nil, r, targetImports{scriptDep: "scripted_build_script"}, label.New("", "scripted", "scripted_lib"))
	if got := strings.Join(r.AttrStrings("deps"), ","); got != ":scripted_build_script" {
		t.Errorf("script-dep deps = %q", got)
	}
	if len(l.errors) != 0 {
		t.Errorf("script-dep errors = %v", l.errors)
	}
	self := rule.NewRule(scriptKind, "scripted_build_script")
	l.Resolve(cfg, resolverIndex(l), nil, self, targetImports{scriptDep: "scripted_build_script"}, label.New("", "scripted", "scripted_build_script"))
	if self.Attr("deps") != nil {
		t.Errorf("self script-dep deps = %v, want none", self.Attr("deps"))
	}
}

func TestValidateTestImportMapping(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{},
		devDeps:     map[string]cargoDependency{},
	}
	c := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust tmapped //pkg:target"}})
	mapped := targetImports{test: []string{"tmapped"}}
	if err := validateCargoImports(c, manifest, testKind, mapped); err != nil {
		t.Errorf("override-only test import rejected: %v", err)
	}
	c.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{{Value: "tmapped"}}}
	if err := validateCargoImports(c, manifest, testKind, mapped); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("test mapping/ignore conflict not reported: %v", err)
	}
}

func TestLocalTestImportResolveOverride(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{},
		devDeps:     map[string]cargoDependency{},
	}
	c := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust tmapped //pkg:target"}})
	local := localCargoImports(c, manifest, targetImports{test: []string{"tmapped"}}, true)
	if strings.Join(local.test, ",") != "tmapped" {
		t.Errorf("override-only local test imports = %+v, want [tmapped]", local.test)
	}
}

func TestDxKindForFlavors(t *testing.T) {
	cases := []struct {
		target cargoTarget
		want   string
	}{
		{cargoTarget{kind: libraryKind}, libraryKind},
		{cargoTarget{kind: libraryKind, flavor: "proc-macro"}, procMacroKind},
		{cargoTarget{kind: libraryKind, flavor: "cdylib"}, sharedKind},
		{cargoTarget{kind: libraryKind, flavor: "staticlib"}, staticKind},
		{cargoTarget{kind: binaryKind}, binaryKind},
		{cargoTarget{kind: testKind}, testKind},
		{cargoTarget{kind: exampleKind}, binaryKind},
		{cargoTarget{kind: benchKind}, benchmarkKind},
	}
	for _, tc := range cases {
		if got := dxKindFor(tc.target); got != tc.want {
			t.Errorf("dxKindFor(%+v) = %q, want %q", tc.target, got, tc.want)
		}
	}
}

func TestWantsUnitTestKinds(t *testing.T) {
	tested := map[string]*FileFacts{"src/lib.rs": {HasTests: true}}
	plain := map[string]*FileFacts{"src/lib.rs": {}}
	cases := []struct {
		name   string
		target cargoTarget
		tree   map[string]*FileFacts
		want   bool
	}{
		{"lib tested", cargoTarget{kind: libraryKind}, tested, true},
		{"lib plain", cargoTarget{kind: libraryKind}, plain, false},
		{"bin tested", cargoTarget{kind: binaryKind}, tested, true},
		{"test never", cargoTarget{kind: testKind}, tested, false},
		{"bench never", cargoTarget{kind: benchKind}, tested, false},
		{"example test=true", cargoTarget{kind: exampleKind, exampleTest: true}, tested, true},
		{"example test=false", cargoTarget{kind: exampleKind}, tested, false},
	}
	for _, tc := range cases {
		if got := wantsUnitTest(language.GenerateArgs{}, tc.target, rule.NewRule(dxKindFor(tc.target), "a"), tc.tree); got != tc.want {
			t.Errorf("%s: wantsUnitTest = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestValidateImportScopes(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{"normal": {external: true}},
		devDeps:     map[string]cargoDependency{"dev": {external: true}},
		buildDeps:   map[string]cargoDependency{"build": {external: true}},
	}
	names := []string{"normal", "dev", "build", "runfiles", "demo", "undeclared"}
	c := fixture.ResolverConfig(t, nil)
	cargo := func(kind string) func(targetImports) error {
		return func(imports targetImports) error { return validateCargoImports(c, manifest, kind, imports) }
	}
	type scope struct {
		rejected []string
		sections string
	}
	devTests := scope{[]string{"build"}, "[dev-dependencies]"}
	script := scope{[]string{"normal", "dev", "runfiles", "demo"}, "[build-dependencies]"}
	for _, tc := range []struct {
		name             string
		validate         func(targetImports) error
		production, test scope
	}{
		{"library", cargo(libraryKind), scope{[]string{"dev", "build"}, "[dependencies]"}, devTests},
		{"test", cargo(testKind), scope{[]string{"build"}, "[dependencies]"}, devTests},
		{
			"example",
			func(imports targetImports) error { return validateExampleImports(c, manifest, imports) },
			scope{[]string{"build"}, "[dependencies] or [dev-dependencies]"},
			devTests,
		},
		{
			"build script",
			func(imports targetImports) error { return validateBuildImports(c, manifest, imports) },
			script,
			script,
		},
	} {
		check := func(kind, name string, want scope, imports targetImports) {
			message := ""
			if err := tc.validate(imports); err != nil {
				message = err.Error()
			}
			wanted := ""
			if slices.Contains(want.rejected, name) {
				wanted = fmt.Sprintf("unresolved %s import %q; declare it in %s or add an exact mapping", kind, name, want.sections)
			}
			if message != wanted {
				t.Errorf("%s: %s import %s: error = %q, want %q", tc.name, kind, name, message, wanted)
			}
		}
		for _, name := range names {
			check("production", name, tc.production, targetImports{production: []string{name}})
			check("test", name, tc.test, targetImports{test: []string{name}})
		}
	}
}

func TestLocalExampleBuildImports(t *testing.T) {
	c := fixture.ResolverConfig(t, nil)
	scoped := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{"local": {}},
		devDeps:     map[string]cargoDependency{"devlocal": {}},
		buildDeps:   map[string]cargoDependency{"buildlocal": {}},
	}
	if got := localCargoExampleImports(c, scoped, targetImports{production: []string{"local", "devlocal", "buildlocal", "sibling"}}); strings.Join(got.production, ",") != "local,devlocal,sibling" || !got.deferred["sibling"] || len(got.deferred) != 1 {
		t.Errorf("example locals = %+v, want [local devlocal sibling] with sibling deferred", got)
	}
	if got := localCargoBuildImports(c, scoped, targetImports{production: []string{"local", "buildlocal", "sibling"}}); strings.Join(got.production, ",") != "buildlocal,sibling" || !got.deferred["sibling"] || len(got.deferred) != 1 {
		t.Errorf("build locals = %+v, want [buildlocal sibling] with sibling deferred", got)
	}
	if got := localCargoBuildImports(c, scoped, targetImports{test: []string{"buildlocal"}}); strings.Join(got.test, ",") != "buildlocal" {
		t.Errorf("build test locals = %+v, want [buildlocal]", got.test)
	}
}

func TestMappedPathsOfEveryTargetWithAManifest(t *testing.T) {
	external := func(name string) map[string]cargoDependency {
		return map[string]cargoDependency{name: {label: name, external: true}}
	}
	manifest := &cargoManifest{packageName: "demo", normalDeps: external("normal"), devDeps: external("dev"), buildDeps: external("build")}
	c := fixture.ResolverConfig(t, []rule.Directive{
		{Key: "resolve", Value: "rust exact @tools//rand"},
		{Key: "resolve_regexp", Value: "rust ^(pattern|normal|dev|build|module)$ @tools//rand"},
	})
	refs := []string{"build", "dev", "exact", "module", "normal", "pattern", "unknown"}
	imports := targetImports{pathRefs: refs, pathRefsTest: refs, declared: map[string]bool{"module": true}}
	for name, tc := range map[string]struct {
		got            targetImports
		want, wantTest string
	}{
		"library": {got: localCargoImports(c, manifest, imports, false), want: "build,dev,exact,pattern"},
		"test":    {got: localCargoImports(c, manifest, imports, true), want: "build,exact,pattern", wantTest: "build,exact,pattern"},
		"example": {got: localCargoExampleImports(c, manifest, imports), want: "build,exact,pattern"},
		"script":  {got: localCargoBuildImports(c, manifest, imports), want: "dev,exact,normal,pattern", wantTest: "dev,exact,normal,pattern"},
	} {
		if got := strings.Join(tc.got.pathRefs, ","); got != tc.want {
			t.Errorf("%s paths = %q, want %q", name, got, tc.want)
		}
		if got := strings.Join(tc.got.pathRefsTest, ","); got != tc.wantTest {
			t.Errorf("%s test paths = %q, want %q", name, got, tc.wantTest)
		}
		if !slices.Contains(tc.got.shadowedRefs, "module") {
			t.Errorf("%s shadowed paths = %q, want module", name, tc.got.shadowedRefs)
		}
	}
}

func TestImportOverrideScopes(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		normalDeps:  map[string]cargoDependency{},
		devDeps:     map[string]cargoDependency{},
		buildDeps:   map[string]cargoDependency{},
	}
	mapped := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust xmapped //pkg:target"}})
	if err := validateCargoImports(mapped, manifest, libraryKind, targetImports{production: []string{"xmapped"}}); err != nil {
		t.Errorf("mapped production import rejected: %v", err)
	}
	if err := validateExampleImports(mapped, manifest, targetImports{production: []string{"xmapped"}, test: []string{"xmapped"}}); err != nil {
		t.Errorf("mapped example import rejected: %v", err)
	}
	if err := validateBuildImports(mapped, manifest, targetImports{production: []string{"xmapped"}, test: []string{"xmapped"}}); err != nil {
		t.Errorf("mapped build import rejected: %v", err)
	}
	if got := localCargoExampleImports(mapped, manifest, targetImports{production: []string{"xmapped"}}); strings.Join(got.production, ",") != "xmapped" {
		t.Errorf("mapped example local = %+v", got.production)
	}
	if got := localCargoBuildImports(mapped, manifest, targetImports{production: []string{"xmapped"}, test: []string{"xmapped"}}); strings.Join(got.production, ",") != "xmapped" || strings.Join(got.test, ",") != "xmapped" {
		t.Errorf("mapped build locals = %+v", got)
	}
	conflict := fixture.ResolverConfig(t, []rule.Directive{{Key: "resolve", Value: "rust xmapped //pkg:target"}})
	conflict.Exts[languageName] = &rustConfig{Ignores: []*common.IgnoreEntry{{Value: "xmapped"}}}
	if err := validateCargoImports(conflict, manifest, libraryKind, targetImports{production: []string{"xmapped"}}); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("production mapping/ignore conflict err = %v", err)
	}
	if err := validateExampleImports(conflict, manifest, targetImports{production: []string{"xmapped"}}); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("example production mapping/ignore conflict err = %v", err)
	}
	if err := validateExampleImports(conflict, manifest, targetImports{test: []string{"xmapped"}}); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("example mapping/ignore conflict err = %v", err)
	}
	if err := validateBuildImports(conflict, manifest, targetImports{production: []string{"xmapped"}}); err == nil || !strings.Contains(err.Error(), "both") {
		t.Errorf("build mapping/ignore conflict err = %v", err)
	}
}

func TestSetScriptAttrsScopes(t *testing.T) {
	manifest := &cargoManifest{
		packageName: "demo",
		buildDeps: map[string]cargoDependency{
			"cc":    {external: true},
			"local": {},
		},
	}
	r := rule.NewRule(scriptKind, "demo_build_script")
	setScriptAttrs(r, manifest, hubCrates{}, false, false)
	if got := exprString(r.Attr("deps")); got != `all_crate_deps(build = True, cargo_only = True)` {
		t.Errorf("script deps = %s", got)
	}
}

func TestSiblingLibFlavorFallback(t *testing.T) {
	ordinary := &cargoManifest{targets: []cargoTarget{
		{kind: libraryKind, name: "flavored", flavor: "proc-macro"},
		{kind: libraryKind, name: "plain"},
		{kind: binaryKind, name: "tool"},
	}}
	if got := siblingLib(ordinary); got == nil || got.name != "plain" {
		t.Errorf("sibling prefers ordinary lib = %+v, want plain", got)
	}
	flavored := &cargoManifest{targets: []cargoTarget{
		{kind: libraryKind, name: "flavored", flavor: "proc-macro"},
		{kind: binaryKind, name: "tool"},
	}}
	if got := siblingLib(flavored); got == nil || got.name != "flavored" {
		t.Errorf("sibling falls back to flavored lib = %+v, want flavored", got)
	}
}

func TestGenerateCargoBuildScript(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"scripted\"\nversion = \"0.5.0\"\nedition = \"2021\"\nbuild = \"build/script.rs\"\n[dependencies]\nserde_json = \"1\"\n[build-dependencies]\ncc = \"1\"\n[lib]\nname = \"scripted_lib\"\npath = \"source/lib.rs\"\n")
	fixture.Write(t, root, "source/lib.rs", "use serde_json::Value;\npub fn value() -> Value {\n    Value::Null\n}\n")
	fixture.Write(t, root, "build/script.rs", "use cc::Build;\nfn main() {\n    let _ = Build::new();\n}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          root,
		RegularFiles: []string{"Cargo.toml", "source/lib.rs", "build/script.rs"},
	})))
	if len(l.errors) != 0 {
		t.Fatalf("script generation errors = %v", l.errors)
	}
	var script *rule.Rule
	for _, r := range result.Gen {
		if r.Kind() == scriptKind {
			script = r
		}
	}
	if script == nil {
		t.Fatalf("no %s rule in %+v", scriptKind, result.Gen)
	}
	if script.Name() != "scripted_build_script" || effectiveCrateRoot(script) != "build/script.rs" || script.AttrString("version") != "0.5.0" || script.AttrString("pkg_name") != "scripted" {
		t.Errorf("script rule = %+v", script)
	}
	if cc, ok := script.Attr("use_cc_toolchain").(*bzl.LiteralExpr); !ok || cc.Token != "1" {
		t.Errorf("script use_cc_toolchain = %v, want 1", script.Attr("use_cc_toolchain"))
	}
	if shell, ok := script.Attr("use_default_shell_env").(*bzl.LiteralExpr); !ok || shell.Token != "0" {
		t.Errorf("script use_default_shell_env = %v, want 0", script.Attr("use_default_shell_env"))
	}
	for _, attr := range []string{"crate_features", "crate_name", "crate_root", "emit_warnings"} {
		if script.Attr(attr) != nil {
			t.Errorf("script writes the default %s", attr)
		}
	}
	for _, imports := range result.Imports {
		if raw, ok := imports.(targetImports); ok && len(raw.production) > 0 {
			if raw.scriptDep != ":scripted_build_script" {
				t.Errorf("consumer scriptDep = %q, want :scripted_build_script", raw.scriptDep)
			}
		}
	}

	badRoot := t.TempDir()
	fixture.Write(t, badRoot, "MODULE.bazel", cratesModule)
	fixture.Write(t, badRoot, "Cargo.toml", "[package]\nname = \"bad\"\nbuild = \"build.rs\"\n[dependencies]\nserde_json = \"1\"\n")
	fixture.Write(t, badRoot, "build.rs", "use serde_json::Value;\nfn main() {\n    let _ = Value::Null;\n}\n")
	bad := &rustLang{}
	bad.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: badRoot}, Dir: badRoot, RegularFiles: []string{"Cargo.toml", "build.rs"}}))
	if len(bad.errors) != 1 || !strings.Contains(bad.errors[0].Message, "build-dependencies") {
		t.Errorf("build scope errors = %v", bad.errors)
	}
}

func TestGenerateCargoBuildScriptByDefault(t *testing.T) {
	cases := []struct {
		name string
		key  string
		want []string
	}{
		{name: "undeclared", want: []string{"app_build_script"}},
		{name: "disabled", key: "build = false\n"},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "MODULE.bazel", cratesModule)
			fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n"+tc.key)
			fixture.Write(t, root, "src/lib.rs", "pub fn value() {}\n")
			fixture.Write(t, root, "build.rs", "fn main() {}\n")
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml", "build.rs"}})))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			var got []string
			for _, r := range result.Gen {
				if r.Kind() == scriptKind {
					got = append(got, r.Name())
				}
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("build scripts = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestBuildScriptUserAttrsPreserved(t *testing.T) {
	for _, attr := range []string{"data", "tools", "build_script_env", "build_script_env_files", "toolchains"} {
		if kindInfo().MergeableAttrs[attr] {
			t.Errorf("MergeableAttrs[%q] = true, want false (user-owned with # keep)", attr)
		}
	}
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"scripted\"\nversion = \"0.5.0\"\nedition = \"2021\"\nbuild = \"build/script.rs\"\n[build-dependencies]\ncc = \"1\"\n[lib]\nname = \"scripted_lib\"\npath = \"source/lib.rs\"\n")
	fixture.Write(t, root, "source/lib.rs", "pub fn value() {}\n")
	fixture.Write(t, root, "build/script.rs", "fn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          root,
		RegularFiles: []string{"Cargo.toml", "source/lib.rs", "build/script.rs"},
	})))
	if len(l.errors) != 0 {
		t.Fatalf("script generation errors = %v", l.errors)
	}
	for _, r := range result.Gen {
		if r.Kind() != scriptKind {
			continue
		}
		for _, attr := range []string{"data", "tools", "build_script_env", "build_script_env_files", "toolchains"} {
			if r.Attr(attr) != nil {
				t.Errorf("generated %s sets %q, want absent (user-owned)", r.Name(), attr)
			}
		}
	}
}

func TestBuildScriptSharesModulesWithTheCrate(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"tool\"\nversion = \"1.0.0\"\nedition = \"2024\"\n")
	fixture.Write(t, root, "src/cmd.rs", "pub const NAME: &str = \"tool\";\n")
	fixture.Write(t, root, "src/main.rs", "mod cmd;\nfn main() {}\n")
	fixture.Write(t, root, "build.rs", "#[path = \"src/cmd.rs\"]\nmod cmd;\nfn main() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(language.GenerateArgs{
		Config:       &config.Config{RepoRoot: root},
		Dir:          root,
		RegularFiles: []string{"Cargo.toml", "build.rs", "src/cmd.rs", "src/main.rs"},
	}))
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", common.Messages(l.errors))
	}
	got := map[string]string{}
	for _, r := range result.Gen {
		got[r.Name()] = strings.Join(r.AttrStrings("srcs"), ",")
	}
	want := map[string]string{"tool": "src/cmd.rs,src/main.rs", "tool_build_script": "build.rs,src/cmd.rs"}
	for name, srcs := range want {
		if got[name] != srcs {
			t.Errorf("%s srcs = %q, want %q (all: %v)", name, got[name], srcs, got)
		}
	}
}

func TestTestsOfAGatedCrateRootAllowNoTests(t *testing.T) {
	cases := map[string]bool{
		"#![cfg(feature = \"slow\")]":               true,
		"#![cfg(unix)]":                             true,
		"#![cfg(all(test, target_os = \"linux\"))]": true,
		"#![cfg(test)]":                             false,
		"":                                          false,
	}
	for attribute, want := range cases {
		root := t.TempDir()
		fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"tool\"\n[features]\nslow = []\n")
		fixture.Write(t, root, "tests/slow.rs", attribute+"\n#[test]\nfn slow() {}\n")
		l := &rustLang{}
		result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml", "tests/slow.rs"}}))
		if len(l.errors) != 0 || len(result.Gen) != 1 {
			t.Fatalf("%q: errors = %v, rules = %d", attribute, common.Messages(l.errors), len(result.Gen))
		}
		if got := result.Gen[0].Attr("allow_empty") != nil; got != want {
			t.Errorf("%q: allow_empty = %v, want %v", attribute, got, want)
		}
	}
}

func TestAskamaTemplatesAreCompileData(t *testing.T) {
	cases := []struct {
		files map[string]string
		want  string
	}{
		{files: map[string]string{"templates/mail/hello.txt": "hi"}, want: "templates/mail/hello.txt"},
		{files: map[string]string{"askama.toml": "[general]\ndirs = [\"pages\"]\n", "pages/a.html": "a", "templates/b.html": "b"}, want: "askama.toml,pages/a.html"},
		{files: map[string]string{}, want: ""},
	}
	for _, tc := range cases {
		root := t.TempDir()
		fixture.Write(t, root, "MODULE.bazel", cratesModule)
		fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"tool\"\n[dependencies]\naskama = \"0.14\"\n")
		fixture.Write(t, root, "src/main.rs", "#[derive(askama::Template)]\n#[template(path = \"hello.txt\")]\nstruct Hello;\nfn main() {}\n")
		for name, content := range tc.files {
			fixture.Write(t, root, name, content)
		}
		l := &rustLang{}
		result := l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml", "src/main.rs"}}))
		if len(l.errors) != 0 || len(result.Gen) != 1 {
			t.Fatalf("errors = %v, rules = %d", common.Messages(l.errors), len(result.Gen))
		}
		if got := strings.Join(result.Gen[0].AttrStrings("compile_data"), ","); got != tc.want {
			t.Errorf("compile_data = %q, want %q", got, tc.want)
		}
	}
}

func TestGenerateNamesAskamaTomlWhenItCannotBeRead(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"tool\"\n[dependencies]\naskama = \"0.14\"\n")
	fixture.Write(t, root, "src/main.rs", "#[derive(askama::Template)]\n#[template(path = \"hello.txt\")]\nstruct Hello;\nfn main() {}\n")
	fixture.Write(t, root, "askama.toml", "[general]\ndirs = \"templates\"\n")
	l := &rustLang{}
	l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml", "src/main.rs"}}))
	if got := common.Messages(l.errors); len(got) != 1 || !strings.HasPrefix(got[0], "rust: askama.toml:2: ") {
		t.Errorf("errors = %q", got)
	}
}

func TestEmitBuildScriptInvalidPackageName(t *testing.T) {
	l := &rustLang{}
	result := &language.GenerateResult{}
	l.emitBuildScript(
		language.GenerateArgs{Config: &config.Config{}},
		"Cargo.toml",
		&cargoManifest{packageName: "---"},
		crateDefaults{},
		"",
		lockedCrates{},
		hubCrates{},
		map[string]bool{},
		newCrateSources(func(string) ([]byte, error) { return nil, nil }),
		map[string]sourceOwner{},
		result,
	)
	if got := strings.Join(common.Messages(l.errors), "\n"); !strings.Contains(got, "normalizes to an empty target name") {
		t.Fatalf("errors = %q, want normalization error", got)
	}
	if len(result.Gen) != 0 || len(result.Imports) != 0 {
		t.Errorf("result = %+v, want nothing emitted", result)
	}
}

func TestGenerateCargoClaimFailuresNameTheLanguageOnce(t *testing.T) {
	cases := []struct {
		name     string
		manifest string
		files    []string
		want     string
	}{
		{
			name:     "undeclared required feature",
			manifest: "[package]\nname = \"app\"\n[[test]]\nname = \"slow\"\npath = \"tests/slow.rs\"\nrequired-features = [\"net\"]\n",
			files:    []string{"tests/slow.rs"},
			want:     `rust: Cargo.toml: the Cargo target slow(rust_test) requires the feature "net", which the manifest does not declare; fix the name or add it to [features]`,
		},
		{
			name:     "libtest bench",
			manifest: "[package]\nname = \"app\"\n[[bench]]\nname = \"speed\"\npath = \"benches/speed.rs\"\n",
			files:    []string{"benches/speed.rs"},
			want:     "rust: Cargo.toml: the Cargo bench speed leaves the libtest harness enabled; benchmarks generate only with harness = false, otherwise keep a handwritten target",
		},
		{
			name:     "shared name",
			manifest: "[package]\nname = \"app\"\n[[bin]]\nname = \"same\"\npath = \"a.rs\"\n[[bin]]\nname = \"same\"\npath = \"b.rs\"\n",
			files:    []string{"a.rs", "b.rs"},
			want:     `rust: Cargo.toml: the Cargo target name "same" is claimed by rust_binary and rust_binary; use distinct authoritative names`,
		},
		{
			name:     "shared path",
			manifest: "[package]\nname = \"app\"\n[[bin]]\nname = \"one\"\npath = \"a.rs\"\n[[bin]]\nname = \"two\"\npath = \"a.rs\"\n",
			files:    []string{"a.rs"},
			want:     `rust: Cargo.toml: the Cargo target path "a.rs" is claimed by one and two; one source may have only one owner`,
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "Cargo.toml", tc.manifest)
			for _, name := range tc.files {
				fixture.Write(t, root, name, "")
			}
			l := &rustLang{}
			l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}}))
			if messages := common.Messages(l.errors); len(messages) != 1 || messages[0] != tc.want {
				t.Errorf("errors = %q, want %q", messages, tc.want)
			}
		})
	}
}

func TestGenerateCargoSliceFailures(t *testing.T) {
	cases := []struct {
		name     string
		manifest string
		files    map[string]string
		want     string
	}{
		{
			name:     "example build-only import",
			manifest: "[package]\nname = \"app\"\n[build-dependencies]\nmissing_crate = \"1\"\n[[example]]\nname = \"demo\"\npath = \"examples/demo.rs\"\n",
			files:    map[string]string{"examples/demo.rs": "use missing_crate::Thing;\nfn main() {}\n"},
			want:     "declare it in [dependencies] or [dev-dependencies]",
		},
		{
			name:     "missing build script",
			manifest: "[package]\nname = \"app\"\nbuild = \"build/missing.rs\"\n[lib]\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": ""},
			want:     "build script build/missing.rs does not exist",
		},
		{
			name:     "broken build script",
			manifest: "[package]\nname = \"app\"\nbuild = \"build.rs\"\n[lib]\npath = \"src/lib.rs\"\n",
			files: map[string]string{
				"src/lib.rs": "",
				"build.rs":   "mod missing;\nfn main() {}\n",
			},
			want: "orphan module",
		},
		{
			name:     "script steals lib sources",
			manifest: "[package]\nname = \"app\"\nbuild = \"src/lib.rs\"\n[lib]\npath = \"src/lib.rs\"\n",
			files:    map[string]string{"src/lib.rs": ""},
			want:     "owned by both",
		},
		{
			name:     "path version mismatch",
			manifest: "[package]\nname = \"app\"\n[dependencies]\nhelper = { path = \"helpers\", version = \"^9\" }\n[lib]\npath = \"src/lib.rs\"\n",
			files: map[string]string{
				"src/lib.rs":         "",
				"helpers/Cargo.toml": "[package]\nname = \"helper\"\nversion = \"0.1.0\"\n",
				"helpers/src/lib.rs": "",
			},
			want: "does not satisfy",
		},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "MODULE.bazel", cratesModule)
			fixture.Write(t, root, "Cargo.toml", tc.manifest)
			for name, content := range tc.files {
				fixture.Write(t, root, name, content)
			}
			l := &rustLang{}
			l.GenerateRules(withSubdirs(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}}))
			if len(l.errors) == 0 || !strings.Contains(strings.Join(common.Messages(l.errors), "\n"), tc.want) {
				t.Errorf("errors = %v, want %q", l.errors, tc.want)
			}
		})
	}
}

func TestGenerateCargoExampleScopes(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "MODULE.bazel", cratesModule)
	fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n[dev-dependencies]\nhelper = { path = \"helpers\" }\n[[example]]\nname = \"demo\"\npath = \"examples/demo.rs\"\ntest = true\n")
	fixture.Write(t, root, "helpers/Cargo.toml", "[package]\nname = \"helper\"\n")
	fixture.Write(t, root, "helpers/src/lib.rs", "")
	fixture.Write(t, root, "examples/demo.rs", "use helper::thing;\nfn main() {}\n#[test]\nfn demo_runs() {}\n")
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
	if len(l.errors) != 0 {
		t.Fatalf("example generation errors = %v", l.errors)
	}
	var binary, wrapper *rule.Rule
	for _, r := range result.Gen {
		switch r.Name() {
		case "demo_example":
			binary = r
		case "demo_example_test":
			wrapper = r
		}
	}
	if binary == nil || binary.Kind() != binaryKind {
		t.Fatalf("demo example binary = %+v", result.Gen)
	}
	if wrapper == nil || wrapper.AttrString("crate") != ":demo_example" {
		t.Errorf("demo example wrapper = %+v", wrapper)
	}
	found := false
	for _, raw := range result.Imports {
		if imports, ok := raw.(targetImports); ok {
			for _, name := range imports.production {
				if name == "helper" {
					found = true
				}
			}
		}
	}
	if !found {
		t.Errorf("example first-party edge missing in %+v", result.Imports)
	}
}

func TestUnitTestGetsPathDepsThatItsCrateLacks(t *testing.T) {
	const windows = "[target.'cfg(windows)'.dependencies]\n"
	for name, tc := range map[string]struct {
		manifest string
		want     bool
		on       []string
	}{
		"dev path dependency":               {"[dependencies]\nserde = \"1\"\n[dev-dependencies]\ntest_support = { path = \"test_support\" }\n", true, nil},
		"path dependency of the crate":      {"[dependencies]\nserde = \"1\"\ntest_support = { path = \"test_support\" }\n", false, nil},
		"path dependency of both":           {"[dependencies]\nserde = \"1\"\ntest_support = { path = \"test_support\" }\n[dev-dependencies]\ntest_support = { path = \"test_support\" }\n", false, nil},
		"path dependency on one platform":   {"[dependencies]\nserde = \"1\"\n" + windows + "test_support = { path = \"test_support\" }\n", false, nil},
		"one platform, but every dev build": {"[dependencies]\nserde = \"1\"\n[dev-dependencies]\ntest_support = { path = \"test_support\" }\n" + windows + "test_support = { path = \"test_support\" }\n", true, nil},
		"one platform, and another for dev": {"[dependencies]\nserde = \"1\"\n" + windows + "test_support = { path = \"test_support\" }\n[target.'cfg(target_os = \"macos\")'.dev-dependencies]\ntest_support = { path = \"test_support\" }\n", true, []string{"@platforms//os:macos", "@platforms//os:windows"}},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "MODULE.bazel", cratesModule)
			fixture.Write(t, root, "Cargo.toml", "[package]\nname = \"app\"\n"+tc.manifest)
			fixture.Write(t, root, "src/lib.rs", "use serde::Serialize;\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn runs() { test_support::setup() }\n}\n")
			fixture.Write(t, root, "test_support/Cargo.toml", "[package]\nname = \"test_support\"\n")
			fixture.Write(t, root, "test_support/src/lib.rs", "pub fn setup() {}\n")
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot = root
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: cfg, Dir: root, RegularFiles: []string{"Cargo.toml"}})))
			i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == testKind })
			if i < 0 {
				t.Fatalf("no unit test in %+v, errors = %v", result.Gen, l.errors)
			}
			test := result.Gen[i]
			l.Resolve(cfg, resolverIndex(l, struct{ pkg, name string }{"test_support", "test_support"}), nil, test, result.Imports[i], label.New("", "", test.Name()))
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			if got := exprString(test.Attr("deps")); strings.Contains(got, `"//test_support"`) != tc.want {
				t.Errorf("deps of the test = %s, want the path dependency: %v", got, tc.want)
			}
			for _, platform := range tc.on {
				if got := exprString(test.Attr("deps")); !strings.Contains(got, `"`+platform+`": ["//test_support"]`) {
					t.Errorf("deps of the test = %s, want the path dependency on %s", got, platform)
				}
			}
		})
	}
}

func TestPathDepProviders(t *testing.T) {
	type provider = struct{ pkg, name string }
	const engine = "[package]\nname = \"engine\"\n"
	for name, tc := range map[string]struct {
		dep, source string
		files       map[string]string
		index       []provider
		want        string
		failed      bool
	}{
		"library with its own name": {
			dep:    `engine = { path = "../engine" }`,
			source: "pub fn run() { engine_core::run() }\n",
			files:  map[string]string{"engine/Cargo.toml": engine + "[lib]\nname = \"engine_core\"\n"},
			index:  []provider{{"engine", "engine_core"}},
			want:   `["//engine:engine_core"]`,
		},
		"imported library with its own name": {
			dep:    `engine = { path = "../engine" }`,
			source: "use engine_core::run;\n",
			files:  map[string]string{"engine/Cargo.toml": engine + "[lib]\nname = \"engine_core\"\n"},
			index:  []provider{{"engine", "engine_core"}},
			want:   `["//engine:engine_core"]`,
		},
		"excluded package": {
			dep:    `engine = { path = "../engine" }`,
			source: "pub fn run() { engine::run() }\n",
			files:  map[string]string{"engine/Cargo.toml": engine, "engine/BUILD.bazel": ""},
			want:   `["//engine"]`,
		},
		"imported excluded package": {
			dep:    `engine = { path = "../engine" }`,
			source: "use engine::run;\n",
			files:  map[string]string{"engine/Cargo.toml": engine, "engine/BUILD.bazel": ""},
			want:   `["//engine"]`,
		},
		"imported folder without a build file": {
			dep:    `engine = { path = "../engine" }`,
			source: "use engine::run;\n",
			files:  map[string]string{"engine/Cargo.toml": engine},
			failed: true,
		},
		"folder without a build file": {
			dep:    `engine = { path = "../engine" }`,
			source: "pub fn run() { engine::run() }\n",
			files:  map[string]string{"engine/Cargo.toml": engine},
			failed: true,
		},
		"folder outside the repository": {
			dep:    `engine = { path = "../../engine" }`,
			source: "pub fn run() { engine::run() }\n",
			failed: true,
		},
		"imported folder outside the repository": {
			dep:    `engine = { path = "../../engine", version = "1" }`,
			source: "use engine::run;\n",
			failed: true,
		},
		"unused folder outside the repository": {
			dep:    `engine = { path = "../../engine", version = "1" }`,
			source: "pub fn run() {}\n",
			want:   `[]`,
		},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "MODULE.bazel", cratesModule)
			fixture.Write(t, root, "app/Cargo.toml", "[package]\nname = \"app\"\n[dependencies]\n"+tc.dep+"\n")
			fixture.Write(t, root, "app/src/lib.rs", tc.source)
			if _, local := tc.files["engine/Cargo.toml"]; local {
				fixture.Write(t, root, "engine/src/lib.rs", "")
			}
			for file, content := range tc.files {
				fixture.Write(t, root, file, content)
			}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot, cfg.ValidBuildFileNames = root, []string{"BUILD.bazel"}
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: cfg, Dir: filepath.Join(root, "app"), Rel: "app", RegularFiles: []string{"Cargo.toml"}})))
			i := slices.IndexFunc(result.Gen, func(r *rule.Rule) bool { return r.Kind() == libraryKind })
			if i < 0 {
				t.Fatalf("no library in %+v, errors = %v", result.Gen, l.errors)
			}
			lib := result.Gen[i]
			l.Resolve(cfg, resolverIndex(l, tc.index...), nil, lib, result.Imports[i], label.New("", "app", lib.Name()))
			if tc.failed {
				if len(l.errors) != 1 || l.errors[0].Import != "engine" {
					t.Errorf("errors = %+v, want one for engine", l.errors)
				}
				return
			}
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			if got := exprString(lib.Attr("deps")); got != tc.want {
				t.Errorf("deps = %s, want %s", got, tc.want)
			}
			if aliases := lib.Attr("aliases"); aliases != nil && strings.Contains(exprString(aliases), "engine") {
				t.Errorf("aliases = %s, want none for the dependency", exprString(aliases))
			}
		})
	}
}

func TestGenerateCargoReportsUnreadableFiles(t *testing.T) {
	const provider = "[package]\nname = \"renamed\"\nversion = \"1.0.0\"\n"
	const renamed = "[package]\nname = \"app\"\n[dependencies]\nhelper = { path = \"../helper\", package = \"renamed\" }\n"
	const versioned = "[package]\nname = \"app\"\n[dependencies]\nhelper = { path = \"../helper\", version = \"1\" }\n"
	const member = "[package]\nname = \"app\"\nedition.workspace = true\n"
	const plain = "[package]\nname = \"app\"\n"
	for _, tc := range []struct {
		name, manifest string
		files          map[string]string
		want           []string
	}{
		{"readable provider", renamed, map[string]string{"helper/Cargo.toml": provider}, nil},
		{"unreadable renamed provider", renamed, map[string]string{"helper/Cargo.toml/child": ""}, []string{"rust: helper/Cargo.toml: "}},
		{"malformed renamed provider", renamed, map[string]string{"helper/Cargo.toml": "[package]\nname = nope\n"}, []string{"rust: helper/Cargo.toml:2: "}},
		{"unreadable versioned provider", versioned, map[string]string{"helper/Cargo.toml/child": ""}, []string{"rust: helper/Cargo.toml: "}},
		{"unreadable workspace manifest", member, map[string]string{"Cargo.toml/child": ""}, []string{"rust: Cargo.toml: "}},
		{"missing lock", plain, nil, nil},
		{"unreadable lock", plain, map[string]string{"app/Cargo.lock/child": ""}, []string{"rust: app/Cargo.lock: "}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.Write(t, root, "MODULE.bazel", cratesModule)
			fixture.Write(t, root, "app/Cargo.toml", tc.manifest)
			fixture.Write(t, root, "app/src/lib.rs", "pub fn run() {}\n")
			fixture.WriteAll(t, root, tc.files)
			l := &rustLang{}
			result := l.GenerateRules(withSubdirs(withBuildFile(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "app"), Rel: "app", RegularFiles: []string{"Cargo.toml"}})))
			fixture.WantErrors(t, common.Messages(l.errors), tc.want...)
			if generated := len(result.Gen) > 0; generated != (len(tc.want) == 0) {
				t.Errorf("generated %v with errors %v", result.Gen, l.errors)
			}
		})
	}
}
