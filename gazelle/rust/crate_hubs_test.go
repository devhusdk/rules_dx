package rust

import (
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

const cratesModule = `crate = use_extension("//:crates.bzl", "crate")
use_repo(crate, "crates")
`

const twoHubModule = `bazel_dep(name = "rules_rs", version = "0.2.7")
crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
crate.from_cargo(name = "main", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
crate.from_cargo(name = "tools", cargo_lock = "//tools:Cargo.lock", cargo_toml = "//tools:Cargo.toml")
use_repo(crate, "main", "tools")
prost = use_extension("@rules_rs//rs:rules_rust_prost.bzl", "rules_rust_prost")
use_repo(prost, "rules_rust_prost")
`

const twoRandLock = `version = 4
[[package]]
name = "app"
version = "0.1.0"
dependencies = ["rand 0.8.5", "serde_json"]
[[package]]
name = "cli"
version = "0.1.0"
dependencies = ["rand 0.9.1"]
[[package]]
name = "itoa"
version = "1.0.15"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "rand"
version = "0.6.5"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "rand"
version = "0.8.5"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "rand"
version = "0.9.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
[[package]]
name = "serde_json"
version = "1.0.140"
source = "registry+https://github.com/rust-lang/crates.io-index"
`

func TestCratesOfPackagesWithoutAManifest(t *testing.T) {
	const both = "[@tools//serde_json, @web//serde_json]"
	for name, c := range map[string]struct {
		workspace, pkg, source, deps string
		local                        []struct{ pkg, name string }
		want                         []string
		failure                      string
	}{
		"nothing listed":                        {source: "use serde_json::Value;", want: []string{"@main//serde_json"}},
		"an import from another listed hub":     {source: "use serde_json::Value;", deps: `"@tools//serde_json"`, want: []string{"@tools//serde_json"}},
		"a path from another listed hub":        {source: "pub fn f() { serde_json::to_string(1); }", deps: `"@tools//serde_json"`, want: []string{"@tools//serde_json"}},
		"another hub with a version":            {source: "use serde_json::Value;", deps: `"@tools//:serde_json-1.0.9"`, want: []string{"@tools//:serde_json-1.0.9"}},
		"an import that two listed hubs offer":  {source: "use serde_json::Value;", deps: `"@tools//serde_json", "@web//serde_json"`, failure: both},
		"a path that two listed hubs offer":     {source: "pub fn f() { serde_json::to_string(1); }", deps: `"@tools//serde_json", "@web//serde_json"`, failure: both},
		"a root alias with a version":           {source: "use rand::Rng;", deps: `"@main//:rand-0.9.1"`, want: []string{"@main//:rand-0.9.1"}},
		"a package with a version":              {source: "use rand::Rng;", deps: `"@main//rand-0.9.1"`, want: []string{"@main//rand-0.9.1"}},
		"two spellings of one crate":            {source: "use rand::Rng;", deps: `"@main//:rand-0.9.1", "@main//rand-0.9.1"`, want: []string{"@main//:rand-0.9.1"}},
		"a version the lock no longer has":      {source: "use serde_json::Value;", deps: `"@main//serde_json-0.9.0"`, want: []string{"@main//serde_json"}},
		"a removed version with two left":       {source: "use rand::Rng;", deps: `"@main//rand-0.7.3"`, failure: "[@main//rand-0.8.5, @main//rand-0.9.1]"},
		"a removed version that is kept":        {source: "use serde_json::Value;", deps: "\"@main//serde_json-0.9.0\",  # keep\n", want: []string{"@main//serde_json-0.9.0"}},
		"a version that no member uses":         {source: "use rand::Rng;", deps: `"@main//:rand-0.6.5"`, want: []string{"@main//:rand-0.6.5"}},
		"a crate that no member uses":           {source: "use itoa::Buffer;", deps: `"@main//itoa-1.0.15"`, want: []string{"@main//itoa-1.0.15"}},
		"a hub name that no member uses":        {source: "use itoa::Buffer;", deps: `"@main//itoa"`, failure: `unresolved import "itoa"`},
		"an import the lock no longer has":      {source: "use gone::f;", deps: `"@main//gone"`, failure: "no longer offers @main//gone"},
		"a path the lock no longer has":         {source: "pub fn f() { gone::f(); }", deps: `"@main//gone"`, failure: `"@main//gone"`},
		"a removed crate that is kept":          {source: "use gone::f;", deps: "\"@main//gone\",  # keep\n", want: []string{"@main//gone"}},
		"a removed crate that is now local":     {source: "use util::f;", deps: `"@main//util"`, local: []struct{ pkg, name string }{{"lib/util", "util"}}, want: []string{"//lib/util"}},
		"another hub over the built-in crate":   {source: "use prost::Message;", deps: `"@tools//prost"`, want: []string{"@tools//prost"}},
		"another hub over a local crate":        {source: "use util::f;", deps: `"@tools//util"`, local: []struct{ pkg, name string }{{"lib/util", "util"}}, want: []string{"@tools//util"}},
		"a listed hub and a listed local crate": {source: "use util::f;", deps: `"@tools//util", "//lib/util"`, local: []struct{ pkg, name string }{{"lib/util", "util"}}, failure: "[//lib/util, @tools//util]"},
		"an excluded folder without a manifest": {workspace: "exclude = [\"third_party\"]\n", pkg: "third_party/gen", source: "use serde_json::Value;", failure: `unresolved import "serde_json"`},
		"an excluded folder with a listed hub":  {workspace: "exclude = [\"third_party\"]\n", pkg: "third_party/gen", source: "use serde_json::Value;", deps: `"@tools//serde_json"`, want: []string{"@tools//serde_json"}},
	} {
		t.Run(name, func(t *testing.T) {
			pkg := c.pkg
			if pkg == "" {
				pkg = "scripts"
			}
			args := fixture.Args(t, pkg, map[string]string{
				"MODULE.bazel":      twoHubModule,
				"Cargo.toml":        "[workspace]\nmembers = []\n" + c.workspace,
				"Cargo.lock":        twoRandLock,
				pkg + "/src/lib.rs": c.source + "\n",
			}, nil)
			file, err := rule.LoadData("BUILD.bazel", pkg, []byte(`rust_library(name = "gen", srcs = ["src/lib.rs"], deps = [`+c.deps+`])`))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot, cfg.ValidBuildFileNames = args.Config.RepoRoot, args.Config.ValidBuildFileNames
			args.Config, args.File = cfg, file
			l := &rustLang{}
			l.Configure(cfg, pkg, file)
			result := l.GenerateRules(withSubdirs(args))
			if len(result.Gen) != 1 {
				t.Fatalf("rules = %v, errors = %v", result.Gen, l.errors)
			}
			r := result.Gen[0]
			l.Resolve(cfg, resolverIndex(l, c.local...), nil, r, result.Imports[0], label.New("", pkg, r.Name()))
			if c.failure != "" {
				if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, c.failure) {
					t.Errorf("errors = %v, want %q", l.errors, c.failure)
				}
				return
			}
			if got := r.AttrStrings("deps"); !slices.Equal(got, c.want) || len(l.errors) != 0 {
				t.Errorf("deps = %q, errors %v; want %q", got, l.errors, c.want)
			}
		})
	}
}

func TestCratesOfPackagesWithAManifest(t *testing.T) {
	const (
		extension = `crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
`
		hubC = `crate.from_cargo(name = "c", cargo_lock = "//sub:Cargo.lock", cargo_toml = "//sub:Cargo.toml")
`
		hubD = `crate.from_cargo(name = "d", cargo_lock = "//sub:Cargo.lock", cargo_toml = "//sub:Cargo.toml")
`
		imported = extension + hubC + `use_repo(crate, "c")
`
		twoHubs = extension + hubC + hubD + `use_repo(crate, "c", "d")
`
		loadA     = `load("@a//sub:data.bzl", "all_crate_deps")` + "\n"
		useSerde  = "use serde::Serialize;\n"
		withTests = useSerde + "#[cfg(test)]\nmod tests { use super::*; #[test] fn t() {} }\n"
	)
	lib := func(deps string) string {
		return `rust_library(name = "sub", srcs = ["src/lib.rs"], deps = ` + deps + ")\n"
	}
	for name, c := range map[string]struct {
		module, source, script, build string
		want                          []string
		failure                       string
	}{
		"a list from the hub that was loaded":       {module: imported, source: useSerde, build: loadA + lib(`["@a//serde", "@a//other"]`), want: []string{"@a//other", "@c//serde"}},
		"a root alias from the hub that was loaded": {module: imported, source: withTests, build: loadA + lib(`["@a//:serde-1.0.1"]`), want: []string{"@c//serde"}},
		"a kept label from the hub that was loaded": {module: imported, source: withTests, build: loadA + lib("[\n\"@a//serde\",  # keep\n]"), want: []string{"@a//serde"}},
		"a select on the hub that was loaded":       {module: imported, source: useSerde, build: loadA + lib(`select({"//:x": ["@a//serde"], "//conditions:default": []})`), failure: `"@a//serde"`},
		"a kept select on the hub that was loaded":  {module: imported, source: "pub fn f() {}\n", build: loadA + lib("select({\n\"//:x\": [\"@a//serde\"],  # keep\n\"//conditions:default\": []})")},
		"a hub that was never loaded":               {module: imported, source: withTests, build: loadA + lib(`["@z//serde"]`), want: []string{"@z//serde"}},
		"a script on the hub that was loaded": {
			module: imported, source: useSerde, script: "fn main() { cc::Build::new(); }\n",
			build: loadA + `rust_build_script(name = "sub_build_script", srcs = ["build.rs"], crate_root = "build.rs", deps = ["@a//cc"])` + "\n" + lib(`["@z//serde"]`),
			want:  []string{":sub_build_script", "@z//serde"},
		},
		"no hub and a listed crate":             {source: withTests, build: lib(`["@crate_index//:serde"]`), want: []string{"@crate_index//:serde"}},
		"no hub and no used crate":              {source: "pub fn f() {}\n", build: lib("[]")},
		"no hub and a used crate":               {source: useSerde, build: lib("[]"), failure: "MODULE.bazel does not import @crates"},
		"no hub and a label from its name":      {source: useSerde, build: lib(`["@crates//serde"]`), failure: "MODULE.bazel does not import @crates"},
		"a hub outside use_repo, listed crate":  {module: extension + hubC, source: useSerde, build: lib(`["@z//serde"]`), want: []string{"@z//serde"}},
		"a hub outside use_repo, used crate":    {module: extension + hubC, source: useSerde, build: lib("[]"), failure: `add "c" to a use_repo call`},
		"a hub outside use_repo, its own label": {module: extension + hubC, source: useSerde, build: lib(`["@c//serde"]`), failure: `add "c" to a use_repo call`},
		"two hubs and a crate from another":     {module: twoHubs, source: useSerde, build: lib(`["@z//serde"]`), want: []string{"@z//serde"}},
		"two hubs and a crate from one of them": {module: twoHubs, source: useSerde, build: lib(`["@d//serde"]`), failure: "the crate hubs [c, d]"},
		"no hub and a call that needs its load": {source: "pub fn f() {}\n", build: `load("@crates//sub:data.bzl", "all_crate_deps")` + "\n" + lib("all_crate_deps()"), failure: "MODULE.bazel does not import @crates"},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{
				"MODULE.bazel":   "bazel_dep(name = \"rules_rs\", version = \"0.2.7\")\n" + c.module,
				"sub/Cargo.toml": "[workspace]\n[package]\nname = \"sub\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nserde = \"1\"\nlog = \"0.4\"\n[build-dependencies]\ncc = \"1\"\n",
				"sub/Cargo.lock": "version = 4\n[[package]]\nname = \"sub\"\nversion = \"0.1.0\"\ndependencies = [\"cc\", \"log\", \"serde\"]\n",
				"sub/src/lib.rs": c.source,
			}
			if c.script != "" {
				files["sub/build.rs"] = c.script
				files["sub/Cargo.toml"] = strings.Replace(files["sub/Cargo.toml"], "edition", "build = \"build.rs\"\nedition", 1)
			}
			args := fixture.Args(t, "sub", files, []string{"Cargo.toml"})
			file, err := rule.LoadData("BUILD.bazel", "sub", []byte(c.build))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot, cfg.ValidBuildFileNames = args.Config.RepoRoot, args.Config.ValidBuildFileNames
			args.Config, args.File = cfg, file
			l := &rustLang{}
			l.Configure(cfg, "sub", file)
			result := l.GenerateRules(withSubdirs(args))
			merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
			for i, r := range result.Gen {
				l.Resolve(cfg, resolverIndex(l), nil, r, result.Imports[i], label.New("", "sub", r.Name()))
			}
			merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, l.Kinds(), nil)
			if c.failure != "" {
				if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, c.failure) {
					t.Errorf("errors = %v, want %q", l.errors, c.failure)
				}
				return
			}
			if len(l.errors) != 0 {
				t.Fatalf("errors = %v", l.errors)
			}
			for _, r := range file.Rules {
				if r.Name() == "sub" && !slices.Equal(r.AttrStrings("deps"), c.want) {
					t.Errorf("deps = %q, want %q", r.AttrStrings("deps"), c.want)
				}
				if deps := r.Attr("deps"); r.Kind() == scriptKind && exprString(deps) != "all_crate_deps(build = True)" {
					t.Errorf("script deps = %s, want only the call", exprString(deps))
				}
			}
			for _, load := range file.Loads {
				if strings.HasPrefix(load.Name(), "@a//") {
					t.Errorf("the load of %s stays", load.Name())
				}
			}
		})
	}
}

func TestSelfContainedTestTakesTheCratesOfItsLibrary(t *testing.T) {
	for name, c := range map[string]struct{ listed, want string }{
		"another hub":            {`"@tools//serde_json"`, "@tools//serde_json"},
		"a removed version":      {`"@main//serde_json-0.9.0"`, "@main//serde_json"},
		"a kept removed version": {"\"@main//serde_json-0.9.0\",  # keep\n", "@main//serde_json-0.9.0"},
	} {
		t.Run(name, func(t *testing.T) {
			args := fixture.Args(t, "scripts", map[string]string{
				"MODULE.bazel":         twoHubModule,
				"Cargo.toml":           "[workspace]\nmembers = []\n",
				"Cargo.lock":           twoRandLock,
				"scripts/src/lib.rs":   "use serde_json::Value;\n#[cfg(test)]\nmod tests;\n",
				"scripts/src/tests.rs": "use super::*;\n#[test]\nfn t() {}\n",
			}, nil)
			file, err := rule.LoadData("BUILD.bazel", "scripts", []byte(`rust_library(name = "gen", srcs = ["src/lib.rs"], deps = [`+c.listed+`])`))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, nil)
			cfg.RepoRoot, cfg.ValidBuildFileNames = args.Config.RepoRoot, args.Config.ValidBuildFileNames
			args.Config, args.File = cfg, file
			l := &rustLang{}
			l.Configure(cfg, "scripts", file)
			result := l.GenerateRules(withSubdirs(args))
			if len(result.Gen) != 2 {
				t.Fatalf("rules = %v, errors = %v", result.Gen, l.errors)
			}
			for i, r := range result.Gen {
				l.Resolve(cfg, resolverIndex(l), nil, r, result.Imports[i], label.New("", "scripts", r.Name()))
				if got := r.AttrStrings("deps"); !slices.Equal(got, []string{c.want}) || len(l.errors) != 0 {
					t.Errorf("%s deps = %q, errors %v; want %q", r.Name(), got, l.errors, c.want)
				}
			}
		})
	}
}
