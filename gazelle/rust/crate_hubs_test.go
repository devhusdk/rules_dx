package rust

import (
	"fmt"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	"github.com/devhusdk/rules_dx/gazelle/common"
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

func mergeUnitTest(t *testing.T, manifest bool, library, tests, build string) *rule.File {
	t.Helper()
	file, errs := generateUnitTest(t, manifest, "", library, tests, build)
	if len(errs) != 0 {
		t.Fatalf("errors = %v, file:\n%s", errs, file.Format())
	}
	return file
}

func generateUnitTest(t *testing.T, manifest bool, parent, library, tests, build string) (*rule.File, []common.GenerationError) {
	t.Helper()
	files := map[string]string{
		"MODULE.bazel":         twoHubModule,
		"Cargo.toml":           "[workspace]\nmembers = []\n",
		"Cargo.lock":           twoRandLock,
		"scripts/src/lib.rs":   library,
		"scripts/src/tests.rs": tests,
	}
	var regular []string
	if manifest {
		regular = []string{"Cargo.toml"}
		files["Cargo.toml"] = "[workspace]\nmembers = [\"scripts\"]\n"
		files["scripts/Cargo.toml"] = "[package]\nname = \"gen\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nserde_json = \"1\"\nrand = \"0.9\"\n"
	}
	args := fixture.Args(t, "scripts", files, regular)
	file, err := rule.LoadData("BUILD.bazel", "scripts", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	root := fixture.DirectivesFile(t, parent)
	cfg := fixture.ResolverConfig(t, root.Directives)
	(&resolve.Configurer{}).Configure(cfg, "scripts", file)
	cfg.RepoRoot, cfg.ValidBuildFileNames = args.Config.RepoRoot, args.Config.ValidBuildFileNames
	args.Config, args.File = cfg, file
	l := &rustLang{}
	l.Configure(cfg, "", root)
	l.Configure(cfg, "scripts", file)
	result := l.GenerateRules(withSubdirs(args))
	if len(result.Gen) != 2 {
		t.Fatalf("rules = %v, errors = %v", result.Gen, l.errors)
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, l.Kinds(), nil)
	for i, r := range result.Gen {
		l.Resolve(cfg, resolverIndex(l), nil, r, result.Imports[i], label.New("", "scripts", r.Name()))
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PostResolve, l.Kinds(), nil)
	if len(file.Rules) != 2 {
		t.Fatalf("file:\n%s", file.Format())
	}
	return file, l.errors
}

func TestUnitTestTakesTheCratesOfItsLibrary(t *testing.T) {
	const (
		tools = `"@tools//serde_json"`
		kept  = "\"@main//serde_json-0.9.0\",  # keep\n"
		split = "#[cfg(test)]\nmod tests;\n"
		same  = "#[cfg(test)]\nmod tests { use serde_json::json; #[test] fn t() {} }\n"
	)
	for _, manifest := range []bool{false, true} {
		for name, c := range map[string]struct {
			tests, library, test string
			want, wantTest       string
		}{
			"another hub":                    {tests: split, library: tools, want: "@tools//serde_json"},
			"a removed version":              {tests: split, library: `"@main//serde_json-0.9.0"`, want: "@main//serde_json"},
			"a kept removed version":         {tests: split, library: kept, want: "@main//serde_json-0.9.0"},
			"a test on the old hub":          {tests: split, library: tools, test: `"@main//serde_json"`, want: "@tools//serde_json"},
			"a test on both hubs":            {tests: split, library: tools, test: `"@main//serde_json", ` + tools, want: "@tools//serde_json"},
			"a test with another spelling":   {tests: split, library: tools, test: `"@tools//:serde_json"`, want: "@tools//serde_json"},
			"a test with a kept label":       {tests: split, library: tools, test: kept, want: "@tools//serde_json", wantTest: "@main//serde_json-0.9.0"},
			"a crate test on the old hub":    {tests: same, library: tools, test: `"@main//serde_json"`, want: "@tools//serde_json"},
			"a crate test with a kept label": {tests: same, library: tools, test: kept, want: "@tools//serde_json", wantTest: "@main//serde_json-0.9.0"},
			"an old hub and an unknown path": {tests: split + "pub fn f() { unknown_root::g(); }\n", library: tools, test: `"@main//serde_json"`, want: "@tools//serde_json"},
		} {
			if manifest && c.want != "@tools//serde_json" {
				continue
			}
			t.Run(fmt.Sprintf("%s, manifest %t", name, manifest), func(t *testing.T) {
				build := "rust_library(name = \"gen\", srcs = [\"src/lib.rs\"], crate_root = \"src/lib.rs\", deps = [" + c.library + "])\n"
				if c.test != "" && c.tests == same {
					build += "rust_test(name = \"gen_test\", crate = \":gen\", deps = [" + c.test + "])\n"
				} else if c.test != "" {
					build += "rust_test(name = \"gen_test\", srcs = [\"src/lib.rs\", \"src/tests.rs\"], crate_root = \"src/lib.rs\", deps = [" + c.test + "])\n"
				}
				file := mergeUnitTest(t, manifest, "use serde_json::Value;\n"+c.tests, "use super::*;\n#[test]\nfn t() {}\n", build)
				for _, r := range file.Rules {
					want := []string{c.want}
					if r.Kind() == testKind && c.wantTest != "" {
						want = []string{c.wantTest}
					} else if r.Kind() == testKind && manifest && c.tests == same {
						want = nil // The library already passes the crate on.
					}
					if got := r.AttrStrings("deps"); !slices.Equal(got, want) {
						t.Errorf("%s deps = %q, want %q", r.Name(), got, want)
					}
				}
			})
		}
	}
}

func TestUnitTestKeepsTheCratesThatItsLibraryDoesNotProvide(t *testing.T) {
	const (
		rand08  = "aliases = {\"@main//rand-0.8.5\": \"rand08\"},  # keep\ndeps = [\"@main//rand-0.8.5\"]"
		resolve = "# gazelle:resolve rust rand08 @main//rand-0.8.5\n"
		useRand = "use rand::Rng;\n#[test]\nfn t() {}\n"
		useNone = "#[test]\nfn t() {}\n"
	)
	for name, c := range map[string]struct {
		manifest      bool
		source, tests string
		directive     string
		library, test string
		crateTest     bool
		want          []string
	}{
		"another version": {
			source: "use rand08::Rng;\n", tests: useRand, directive: resolve, library: rand08, test: `"@main//rand-0.9.1"`,
			want: []string{"@main//rand-0.8.5", "@main//rand-0.9.1"},
		},
		"another version of a crate test": {
			source: "use rand08::Rng;\n", tests: useRand, directive: resolve, library: rand08, test: `"@main//rand-0.9.1"`, crateTest: true,
			want: []string{"@main//rand-0.9.1"},
		},
		"a kept other version": {
			source: "use rand08::Rng;\n", tests: useRand, directive: resolve, library: rand08, test: "\"@main//rand-0.9.1\",  # keep\n",
			want: []string{"@main//rand-0.8.5", "@main//rand-0.9.1"},
		},
		"a library that moved to another version": {
			source: "use rand::Rng;\n", tests: useRand, library: `deps = ["@main//rand-0.9.1"]`, test: `"@main//rand-0.8.5"`,
			want: []string{"@main//rand-0.9.1"},
		},
		"a crate test of a library that moved to another version": {
			source: "use rand::Rng;\n", tests: useRand, library: `deps = ["@main//rand-0.9.1"]`, test: `"@main//rand-0.8.5"`, crateTest: true,
			want: []string{"@main//rand-0.9.1"},
		},
		"a version that a resolve line maps to its own name": {
			source: "use rand::Rng;\n", tests: useRand, directive: "# gazelle:resolve rust rand @main//rand-0.9.1\n",
			library: `deps = ["@main//rand-0.9.1"]`, test: `"@main//rand-0.8.5"`,
			want: []string{"@main//rand-0.9.1"},
		},
		"a resolve line with another spelling": {
			source: "use rand08::Rng;\n", tests: useRand, directive: "# gazelle:resolve rust rand08 @main//:rand-0.8.5\n",
			library: `deps = ["@main//:rand-0.8.5"]`, test: `"@main//rand-0.9.1", "@main//rand-0.8.5"`,
			want: []string{"@main//:rand-0.8.5", "@main//rand-0.9.1"},
		},
		"a version instead of the plain name": {
			manifest: true, tests: useNone, library: `deps = ["@tools//serde_json-1.0.9"]`, test: `"@tools//serde_json"`,
			want: []string{"@tools//serde_json-1.0.9"},
		},
		"a target of the same name": {
			manifest: true, tests: useNone, library: `deps = ["@a//:lib"]`, test: `"@b//:lib"`,
			want: []string{"@a//:lib", "@b//:lib"},
		},
		"a target of the same name in a crate test": {
			manifest: true, tests: useNone, library: `deps = ["@a//:lib"]`, test: `"@b//:lib"`, crateTest: true,
			want: []string{"@b//:lib"},
		},
		"a kept target of the same name": {
			manifest: true, tests: useNone, library: `deps = ["@a//:lib"]`, test: "\"@b//:lib\",  # keep\n",
			want: []string{"@a//:lib", "@b//:lib"},
		},
	} {
		t.Run(name, func(t *testing.T) {
			build := c.directive + "rust_library(name = \"gen\", srcs = [\"src/lib.rs\"], crate_root = \"src/lib.rs\", " + c.library + ")\n"
			source := c.source + "#[cfg(test)]\nmod tests;\n"
			if c.crateTest {
				source = c.source + "#[cfg(test)]\nmod tests {\n" + c.tests + "}\n"
				build += "rust_test(name = \"gen_test\", crate = \":gen\", deps = [" + c.test + "])\n"
			} else {
				build += "rust_test(name = \"gen_test\", srcs = [\"src/lib.rs\", \"src/tests.rs\"], crate_root = \"src/lib.rs\", deps = [" + c.test + "])\n"
			}
			for _, run := range []string{"first", "second"} {
				file := mergeUnitTest(t, c.manifest, source, c.tests, build)
				for _, r := range file.Rules {
					if got := slices.Sorted(slices.Values(r.AttrStrings("deps"))); r.Kind() == testKind && !slices.Equal(got, c.want) {
						t.Errorf("%s run: deps = %q, want %q", run, got, c.want)
					}
				}
				build = string(file.Format())
			}
		})
	}
}

func TestUnitTestFollowsItsLibraryInOneRun(t *testing.T) {
	const useRand = "use rand::Rng;\n#[test]\nfn t() {}\n"
	for name, c := range map[string]struct {
		manifest          bool
		parent, directive string
		source, tests     string
		library, test     string
		want              []string
	}{
		"a resolve line over the one of a parent": {
			parent: "# gazelle:resolve rust rand @main//rand-0.8.5\n", directive: "# gazelle:resolve rust rand @main//rand-0.9.1\n",
			source: "use rand::Rng;\n", tests: useRand, library: `"@main//rand-0.9.1"`, test: `"@main//rand-0.8.5"`,
			want: []string{"@main//rand-0.9.1"},
		},
		"a resolve line over the one of a parent, with a manifest": {
			manifest: true,
			parent:   "# gazelle:resolve rust rand @tools//rand-0.8.5\n", directive: "# gazelle:resolve rust rand @tools//rand-0.9.1\n",
			source: "use rand::Rng;\n", tests: useRand, library: `"@tools//rand-0.9.1"`, test: `"@tools//rand-0.8.5"`,
			want: []string{"@tools//rand-0.9.1"},
		},
		"an alias over the one of a parent, with a manifest": {
			manifest: true,
			parent:   "# gazelle:resolve rust rand @tools//rand-0.8.5\n# gazelle:resolve rust old @tools//rand-0.8.5\n", directive: "# gazelle:resolve rust rand @tools//rand-0.9.1\n",
			source: "use rand::Rng;\n", tests: "use old::Rng;\n" + useRand, library: `"@tools//rand-0.9.1"`, test: `"@tools//rand-0.8.5"`,
			want: []string{"@tools//rand-0.8.5", "@tools//rand-0.9.1"},
		},
		"a pattern over the one of a parent, with a manifest": {
			manifest: true,
			parent:   "# gazelle:resolve_regexp rust ^rand$ @tools//rand-0.8.5\n", directive: "# gazelle:resolve rust rand @tools//rand-0.9.1\n",
			source: "use rand::Rng;\n", tests: useRand, library: `"@tools//rand-0.9.1"`, test: `"@tools//rand-0.8.5"`,
			want: []string{"@tools//rand-0.9.1"},
		},
		"a new resolve line": {
			directive: "# gazelle:resolve rust rand @main//rand-0.9.1\n",
			source:    "use rand::Rng;\n", tests: useRand, library: `"@main//rand-0.8.5"`, test: `"@main//rand-0.8.5"`,
			want: []string{"@main//rand-0.9.1"},
		},
		"an import that is gone": {
			tests: "#[test]\nfn t() {}\n", library: `"@main//rand-0.8.5"`, test: `"@main//rand-0.8.5"`,
		},
		"a kept label": {
			directive: "# gazelle:resolve rust rand @main//rand-0.9.1\n",
			source:    "use rand::Rng;\n", tests: useRand, library: "\"@tools//serde_json\",  # keep\n", test: `"@main//serde_json"`,
			want: []string{"@main//rand-0.9.1", "@tools//serde_json"},
		},
		"a new crate in the library": {
			source: "use serde_json::Value;\n", tests: "#[test]\nfn t() {}\n", test: `"@tools//serde_json"`,
			want: []string{"@main//serde_json"},
		},
	} {
		t.Run(name, func(t *testing.T) {
			build := c.directive + "rust_library(name = \"gen\", srcs = [\"src/lib.rs\"], crate_root = \"src/lib.rs\", deps = [" + c.library + "])\n" +
				"rust_test(name = \"gen_test\", srcs = [\"src/lib.rs\", \"src/tests.rs\"], crate_root = \"src/lib.rs\", deps = [" + c.test + "])\n"
			first := ""
			for _, run := range []string{"first", "second"} {
				file, errs := generateUnitTest(t, c.manifest, c.parent, c.source+"#[cfg(test)]\nmod tests;\n", c.tests, build)
				if len(errs) != 0 {
					t.Fatalf("%s run: errors = %v", run, errs)
				}
				for _, r := range file.Rules {
					if got := slices.Sorted(slices.Values(r.AttrStrings("deps"))); r.Kind() == testKind && !slices.Equal(got, c.want) {
						t.Errorf("%s run: deps = %q, want %q", run, got, c.want)
					}
				}
				build = string(file.Format())
				if run == "second" && build != first {
					t.Errorf("the second run changed\n%s\nto\n%s", first, build)
				}
				first = build
			}
		})
	}
}

func TestUnitTestThatCompilesItsLibraryNeedsTheCratesInItsSelect(t *testing.T) {
	build := `rust_library(name = "gen", srcs = ["src/lib.rs"], crate_root = "src/lib.rs", deps = select({"//conditions:default": ["@tools//serde_json"]}))
rust_test(name = "gen_test", srcs = ["src/lib.rs", "src/tests.rs"], crate_root = "src/lib.rs")
`
	file := mergeUnitTest(t, false, "use serde_json::Value;\n#[cfg(test)]\nmod tests;\n", "#[test]\nfn t() {}\n", build)
	for _, r := range file.Rules {
		if got := r.AttrStrings("deps"); r.Kind() == testKind && !slices.Equal(got, []string{"@main//serde_json"}) {
			t.Errorf("deps = %q, want the crate", got)
		}
	}
}

func TestImportDoesNotTakeACrateThatIsMappedToAnotherName(t *testing.T) {
	const directive = "# gazelle:resolve rust rand08 @main//rand-0.8.5\n"
	for name, crateTest := range map[string]bool{"self-contained": false, "crate": true} {
		t.Run(name, func(t *testing.T) {
			tests := "use rand::Rng;\n#[test]\nfn t() {}\n"
			source := "use rand08::Rng;\n#[cfg(test)]\nmod tests;\n"
			if crateTest {
				source = "use rand08::Rng;\n#[cfg(test)]\nmod tests {\n" + tests + "}\n"
			}
			build := directive + "rust_library(name = \"gen\", srcs = [\"src/lib.rs\"], crate_root = \"src/lib.rs\", deps = [\"@main//rand-0.8.5\"])\n"
			for _, run := range []string{"first", "second"} {
				file, errs := generateUnitTest(t, false, "", source, tests, build)
				if len(errs) != 1 || !strings.Contains(errs[0].Message, `ambiguous import "rand" resolves to [@main//rand-0.8.5, @main//rand-0.9.1]`) {
					t.Errorf("%s run: errors = %v, want one ambiguous import", run, errs)
				}
				build = string(file.Format())
			}
		})
	}
}
