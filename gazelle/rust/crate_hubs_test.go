package rust

import (
	"fmt"
	"math/rand/v2"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/resolve"
	bzl "github.com/bazelbuild/buildtools/build"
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
		line                         string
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
		"a mapped hub and a listed local crate": {source: "use util::f;", deps: `"@tools//util", "//lib/util"`, line: "# gazelle:resolve rust old @tools//util\n", local: []struct{ pkg, name string }{{"lib/util", "util"}}, want: []string{"//lib/util"}},
		"an excluded folder without a manifest": {workspace: "exclude = [\"third_party\"]\n", pkg: "third_party/gen", source: "use serde_json::Value;", failure: `unresolved import "serde_json"`},
		"an excluded folder with a listed hub":  {workspace: "exclude = [\"third_party\"]\n", pkg: "third_party/gen", source: "use serde_json::Value;", deps: `"@tools//serde_json"`, want: []string{"@tools//serde_json"}},
	} {
		t.Run(name, func(t *testing.T) {
			pkg := c.pkg
			if pkg == "" {
				pkg = "scripts"
			}
			files := map[string]string{
				"MODULE.bazel":      twoHubModule,
				"Cargo.toml":        "[workspace]\nmembers = []\n" + c.workspace,
				"Cargo.lock":        twoRandLock,
				pkg + "/src/lib.rs": c.source + "\n",
			}
			for _, local := range c.local {
				files[local.pkg+"/BUILD.bazel"] = ""
			}
			args := fixture.Args(t, pkg, files, nil)
			file, err := rule.LoadData("BUILD.bazel", pkg, []byte(c.line+`rust_library(name = "gen", srcs = ["src/lib.rs"], deps = [`+c.deps+`])`))
			if err != nil {
				t.Fatal(err)
			}
			cfg := fixture.ResolverConfig(t, nil)
			(&resolve.Configurer{}).Configure(cfg, pkg, file)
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
		unlocked, spareBuildDep       bool
		want, wantScript              []string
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
		"a script that uses every build crate": {
			module: imported, source: useSerde, script: "fn main() { cc::Build::new(); pkg_config::probe_library(\"z\"); }\n", spareBuildDep: true,
			build: lib("[]"), want: []string{":sub_build_script", "@c//serde"},
		},
		"a script that uses one of two build crates": {
			module: imported, source: useSerde, script: "fn main() { cc::Build::new(); }\n", spareBuildDep: true,
			build: lib("[]"), want: []string{":sub_build_script", "@c//serde"}, wantScript: []string{"@c//cc"},
		},
		"a crate the manifest dropped and nothing uses": {module: imported, source: "pub fn f() {}\n", build: loadA + lib(`["@c//gone"]`)},
		"no hub and a listed crate":                     {source: withTests, build: lib(`["@crate_index//:serde"]`), want: []string{"@crate_index//:serde"}},
		"no hub and no used crate":                      {source: "pub fn f() {}\n", build: lib("[]")},
		"no hub and a used crate":                       {source: useSerde, build: lib("[]"), failure: "MODULE.bazel does not import @crates"},
		"no hub, no lock and a used crate":              {unlocked: true, source: useSerde, build: lib("[]"), failure: "has no sub/Cargo.lock; run dx generate --apply"},
		"no hub and a label from its name":              {source: useSerde, build: lib(`["@crates//serde"]`), failure: "MODULE.bazel does not import @crates"},
		"a hub outside use_repo, listed crate":          {module: extension + hubC, source: useSerde, build: lib(`["@z//serde"]`), want: []string{"@z//serde"}},
		"a hub outside use_repo, used crate":            {module: extension + hubC, source: useSerde, build: lib("[]"), failure: `add "c" to a use_repo call`},
		"a hub outside use_repo, its own label":         {module: extension + hubC, source: useSerde, build: lib(`["@c//serde"]`), failure: `add "c" to a use_repo call`},
		"two hubs and a crate from another":             {module: twoHubs, source: useSerde, build: lib(`["@z//serde"]`), want: []string{"@z//serde"}},
		"two hubs and a crate from one of them":         {module: twoHubs, source: useSerde, build: lib(`["@d//serde"]`), failure: "the crate hubs [c, d]"},
		"no hub and a call that needs its load":         {source: "pub fn f() {}\n", build: `load("@crates//sub:data.bzl", "all_crate_deps")` + "\n" + lib("all_crate_deps()"), failure: "MODULE.bazel does not import @crates"},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{
				"MODULE.bazel":   "bazel_dep(name = \"rules_rs\", version = \"0.2.7\")\n" + c.module,
				"sub/Cargo.toml": "[workspace]\n[package]\nname = \"sub\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\nserde = \"1\"\nlog = \"0.4\"\n[build-dependencies]\ncc = \"1\"\n",
				"sub/Cargo.lock": "version = 4\n[[package]]\nname = \"sub\"\nversion = \"0.1.0\"\ndependencies = [\"cc\", \"log\", \"serde\"]\n",
				"sub/src/lib.rs": c.source,
			}
			if c.spareBuildDep {
				files["sub/Cargo.toml"] += "pkg-config = \"0.3\"\n"
				files["sub/Cargo.lock"] = strings.Replace(files["sub/Cargo.lock"], `"log", `, `"log", "pkg-config", `, 1)
			}
			if c.unlocked {
				delete(files, "sub/Cargo.lock")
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
				if deps := r.Attr("deps"); r.Kind() == scriptKind {
					if c.wantScript != nil {
						if got := r.AttrStrings("deps"); !slices.Equal(got, c.wantScript) {
							t.Errorf("script deps = %s, want %q", exprString(deps), c.wantScript)
						}
					} else if exprString(deps) != "all_crate_deps(build = True)" {
						t.Errorf("script deps = %s, want only the call", exprString(deps))
					}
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
	file, errs, _ := trackUnitTest(t, manifest, parent, library, tests, build)
	return file, errs
}

func trackUnitTest(t *testing.T, manifest bool, parent, library, tests, build string) (*rule.File, []common.GenerationError, []*common.DirectiveLine) {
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
	directives, _ := common.TrackDirectives(cfg, "", root)
	l.Configure(cfg, "", root)
	own, _ := common.TrackDirectives(cfg, "scripts", file)
	l.Configure(cfg, "scripts", file)
	directives = slices.Concat(directives, own)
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
	return file, l.errors, directives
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
		"another name over the one of a parent, with a manifest": {
			manifest: true,
			parent:   "# gazelle:resolve rust old @tools//rand-0.8.5\n", directive: "# gazelle:resolve rust old @tools//rand-0.9.1\n",
			source: "use old::Rng;\n", tests: "use old::Rng;\n#[test]\nfn t() {}\n", library: `"@tools//rand-0.9.1"`, test: `"@tools//rand-0.8.5"`,
			want: []string{"@tools//rand-0.9.1"},
		},
		"another name over the pattern of a parent, with a manifest": {
			manifest: true,
			parent:   "# gazelle:resolve_regexp rust ^old$ @tools//rand-0.8.5\n", directive: "# gazelle:resolve rust old @tools//rand-0.9.1\n",
			source: "use old::Rng;\n", tests: "use old::Rng;\n#[test]\nfn t() {}\n", library: `"@tools//rand-0.9.1"`, test: `"@tools//rand-0.8.5"`,
			want: []string{"@tools//rand-0.9.1"},
		},
		"a crate that lost its other name and is used under its own": {
			parent: "# gazelle:resolve rust old @tools//zed-1.0.8\n", directive: "# gazelle:resolve rust old @tools//zed-1.0.9\n",
			source: "use old::Rng;\n", tests: "use zed::Rng;\n#[test]\nfn t() {}\n", library: `"@tools//zed-1.0.9"`, test: `"@tools//zed-1.0.8"`,
			want: []string{"@tools//zed-1.0.8", "@tools//zed-1.0.9"},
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

func TestListedCrateProvidesBothItsNames(t *testing.T) {
	const zed, tools = "@vendor//zed-1.0.9", "@tools//serde_json"
	for name, c := range map[string]struct{ line, label, comma, code string }{
		"an import from another hub":     {"resolve rust sj ", tools, "", "use serde_json::Value;\n"},
		"a path from another hub":        {"resolve rust sj ", tools, "", "pub fn f() { serde_json::to_string(1); }\n"},
		"an import":                      {"resolve rust old ", zed, "", "use zed::X;\n"},
		"an import and a pattern":        {"resolve_regexp rust ^old$ ", zed, "", "use zed::X;\n"},
		"an import of a kept label":      {"resolve rust old ", zed, ",  # keep\n", "use zed::X;\n"},
		"a path":                         {"resolve rust old ", zed, "", "pub fn f() { zed::f(); }\n"},
		"an import under both names":     {"resolve rust old ", zed, "", "use old::Y;\nuse zed::X;\n"},
		"a kept import under both names": {"resolve rust old ", zed, ",  # keep\n", "use old::Y;\nuse zed::X;\n"},
		"a path under both names":        {"resolve rust old ", zed, "", "use old::Y;\npub fn f() { zed::f(); }\n"},
	} {
		t.Run(name, func(t *testing.T) {
			deps := "[\"" + c.label + "\"" + c.comma + "]"
			file, errs := generateUnitTest(t, false, "# gazelle:"+c.line+c.label+"\n", c.code+"#[cfg(test)]\nmod tests;\n", "#[test]\nfn t() {}\n", unitTestBuild(deps, deps, false))
			if len(errs) != 0 {
				t.Fatalf("errors = %v", errs)
			}
			for _, r := range file.Rules {
				if got := r.AttrStrings("deps"); !slices.Equal(got, []string{c.label}) {
					t.Errorf("%s deps = %q, want %q", r.Name(), got, c.label)
				}
			}
		})
	}
}

func TestCrateWithoutAnotherNameIsChosenOverOneThatHasOne(t *testing.T) {
	const (
		old, current = "@main//rand-0.8.5", "@main//rand-0.9.1"
		line         = "# gazelle:resolve rust rand08 @main//rand-0.8.5\n"
		pattern      = "# gazelle:resolve_regexp rust ^rand08$ @main//rand-0.8.5\n"
		both         = "[\"@main//rand-0.8.5\", \"@main//rand-0.9.1\"]"
		bothKept     = "[\n\"@main//rand-0.8.5\",  # keep\n\"@main//rand-0.9.1\",  # keep\n]"
		use, path    = "use rand::Rng;\n", "pub fn f() { rand::random(); }\n"
	)
	for name, c := range map[string]struct {
		lines, source, tests, library, test string
		crateTest                           bool
		want, wantTest                      []string
		ambiguous                           string
	}{
		"an import":                          {lines: line, source: use, library: both, test: both, want: []string{current}, wantTest: []string{current}},
		"a path":                             {lines: line, source: path, library: both, test: both, want: []string{current}, wantTest: []string{current}},
		"a pattern":                          {lines: pattern, source: use, library: both, test: both, want: []string{current}, wantTest: []string{current}},
		"kept labels":                        {lines: line, source: use, library: bothKept, test: bothKept, want: []string{old, current}, wantTest: []string{old, current}},
		"a test of a crate":                  {lines: line, tests: use, crateTest: true, library: "[]", test: both, wantTest: []string{current}},
		"a library that lists the other one": {lines: line, tests: use, crateTest: true, library: "[\n\"@main//rand-0.8.5\",  # keep\n]", test: "[\"" + current + "\"]", want: []string{old}, wantTest: []string{current}},
		"a test that lists the other one":    {lines: line, tests: use, crateTest: true, library: "[\n\"@main//rand-0.9.1\",  # keep\n]", test: "[\"" + old + "\"]", want: []string{current}, wantTest: []string{current}},
		"two without another name":           {source: use, library: both, test: both, ambiguous: "[@main//rand-0.8.5, @main//rand-0.9.1]"},
		"two hubs without another name":      {lines: line, source: use, library: `["@main//rand-0.8.5", "@main//rand-0.9.1", "@tools//rand-0.9.1"]`, test: "[]", ambiguous: "[@main//rand-0.9.1, @tools//rand-0.9.1]"},
		"two with another name":              {lines: line + "# gazelle:resolve rust rand09 @main//rand-0.9.1\n", source: use, library: both, test: both, ambiguous: "[@main//rand-0.8.5, @main//rand-0.9.1]"},
		"two of which one is not listed":     {lines: "# gazelle:resolve rust old @vendor//zed-1.0.8\n# gazelle:resolve rust new @vendor//zed-1.0.9\n", source: "use old::A;\nuse new::B;\nuse zed::C;\n", library: `["@vendor//zed-1.0.8"]`, test: "[]", ambiguous: "[@vendor//zed-1.0.8, @vendor//zed-1.0.9]"},
		"a path to two that are not listed":  {lines: "# gazelle:resolve rust old @vendor//zed-1.0.8\n# gazelle:resolve rust new @vendor//zed-1.0.9\n", source: "use old::A;\nuse new::B;\npub fn f() { zed::f(); }\n", library: "[]", test: "[]", ambiguous: "[@vendor//zed-1.0.8, @vendor//zed-1.0.9]"},
		"two whose other names are used":     {lines: "# gazelle:resolve rust old @vendor//zed-1.0.8\n# gazelle:resolve rust new @vendor//zed-1.0.9\n", source: "use old::A;\nuse new::B;\nuse zed::C;\n", library: `["@vendor//zed-1.0.8", "@vendor//zed-1.0.9"]`, test: "[]", ambiguous: "[@vendor//zed-1.0.8, @vendor//zed-1.0.9]"},
	} {
		t.Run(name, func(t *testing.T) {
			source, tests := c.source+"#[cfg(test)]\nmod tests;\n", c.tests+"#[test]\nfn t() {}\n"
			if c.crateTest {
				source = c.source + "#[cfg(test)]\nmod tests {\n" + tests + "}\n"
			}
			file, errs := generateUnitTest(t, false, c.lines, source, tests, unitTestBuild(c.library, c.test, c.crateTest))
			if c.ambiguous != "" {
				if len(errs) == 0 || errs[0].Kind != common.KindAmbiguousImport || !strings.Contains(errs[0].Message, c.ambiguous) {
					t.Errorf("errors = %v, want %q", errs, c.ambiguous)
				}
				return
			}
			if len(errs) != 0 {
				t.Fatalf("errors = %v", errs)
			}
			for _, r := range file.Rules {
				want := c.want
				if r.Kind() == testKind {
					want = c.wantTest
				}
				if got := r.AttrStrings("deps"); !slices.Equal(got, want) {
					t.Errorf("%s deps = %q, want %q", r.Name(), got, want)
				}
			}
		})
	}
}

func TestMappedNameThatTheCrateDeclaresItselfAddsNoDep(t *testing.T) {
	for name, c := range map[string]struct{ line, source, module string }{
		"a module":                  {line: "resolve rust db //db", source: "mod db { pub fn q() {} }\n", module: "use super::*;\npub fn f() { db::q(); }\n"},
		"a module and a pattern":    {line: "resolve_regexp rust ^db$ //db", source: "mod db { pub fn q() {} }\n", module: "use super::*;\npub fn f() { db::q(); }\n"},
		"another name of the crate": {line: "resolve rust gen //scripts:gen", source: "extern crate self as gen;\npub fn q() {}\n", module: "pub fn f() { gen::q(); }\n"},
	} {
		t.Run(name, func(t *testing.T) {
			file, errs := generateUnitTest(t, true, "", c.source+"mod tests;\n", c.module+"#[test]\nfn t() {}\n", "# gazelle:"+c.line+"\n"+unitTestBuild("[]", "[]", false))
			if len(errs) != 0 {
				t.Fatalf("errors = %v", errs)
			}
			for _, r := range file.Rules {
				if got := r.AttrStrings("deps"); len(got) != 0 {
					t.Errorf("%s deps = %q, want none", r.Name(), got)
				}
			}
		})
	}
}

func TestTargetNeverGetsItselfAsADep(t *testing.T) {
	for name, module := range map[string]string{"an import": "use gen::q;\n", "a path": "pub fn f() { gen::q(); }\n"} {
		for _, manifest := range []bool{false, true} {
			t.Run(fmt.Sprintf("%s, manifest %t", name, manifest), func(t *testing.T) {
				build := "# gazelle:resolve rust gen //scripts:gen\n" + unitTestBuild("[]", "[]", false)
				file, errs := generateUnitTest(t, manifest, "", "pub fn q() {}\nmod tests;\n", module+"#[test]\nfn t() {}\n", build)
				if len(errs) != 0 {
					t.Fatalf("errors = %v", errs)
				}
				for _, r := range file.Rules {
					if got := r.AttrStrings("deps"); r.Kind() == libraryKind && len(got) != 0 {
						t.Errorf("deps = %q, want none", got)
					}
				}
			})
		}
	}
}

func TestInheritedCrateStaysNextToAKeptLabelOfTheTest(t *testing.T) {
	const inherited = "@tools//rand-0.9.1"
	for name, c := range map[string]struct{ source, tests string }{
		"a path":                              {tests: "fn f() { zed::make(); }\n"},
		"a path next to a module of the name": {tests: "mod inner { pub mod zed {} }\nfn f() { zed::make(); }\n"},
		"a path and a module of the library":  {source: "mod inner { pub mod zed {} }\n", tests: "fn f() { zed::make(); }\n"},
	} {
		for _, manifest := range []bool{false, true} {
			t.Run(fmt.Sprintf("%s, manifest %t", name, manifest), func(t *testing.T) {
				build := "# gazelle:resolve_regexp rust ^zed$ " + inherited + "\n" +
					unitTestBuild("[\n\""+inherited+"\",  # keep\n]", "[\n\"@main//rand-0.9.1\",  # keep\n\""+inherited+"\",\n]", false)
				file := mergeUnitTest(t, manifest, c.source+"#[cfg(test)]\nmod tests;\n", c.tests+"#[test]\nfn t() {}\n", build)
				for _, r := range file.Rules {
					if got := r.AttrStrings("deps"); r.Kind() == testKind && !slices.Contains(got, inherited) {
						t.Errorf("deps = %q, want %s in them", got, inherited)
					}
				}
			})
		}
	}
}

func TestCrateTestKeepsTheCrateOfAPathThatItsModuleHides(t *testing.T) {
	const listed = "@tools//rand-0.8.5"
	build := "# gazelle:resolve_regexp rust ^zed$ " + listed + "\n# gazelle:resolve rust old @main//rand-0.8.5\n" +
		unitTestBuild("[]", "[\""+listed+"\"] + select({\"//:x\": [\"@tools//rand-0.9.1\"], \"//conditions:default\": []})", true)
	for name, c := range map[string]struct{ source, tests string }{
		"in the library": {source: "pub fn g() { zed::make(); }\n"},
		"in the test":    {tests: "fn g() { zed::make(); }\n"},
	} {
		t.Run(name, func(t *testing.T) {
			source := "pub fn f() { old::make(); }\n" + c.source + "#[cfg(test)]\nmod tests {\nmod inner { pub mod zed {} }\n" + c.tests + "#[test]\nfn t() {}\n}\n"
			file := mergeUnitTest(t, false, source, "", build)
			for _, r := range file.Rules {
				if got := bzl.FormatString(r.Attr("deps")); r.Kind() == testKind && !strings.Contains(got, listed) {
					t.Errorf("deps = %s, want %s in them", got, listed)
				}
			}
		})
	}
}

func TestDeclaredNameThatNoLineMapsKeepsNoReplacedCrate(t *testing.T) {
	const kept, replaced = "@main//rand-0.9.1", "@tools//rand-0.9.1"
	source := "pub fn f() { zed::make(); old::make(); }\n#[cfg(test)]\nmod tests;\n"
	tests := "mod inner { pub mod rand {} }\nfn f() { rand::make(); }\n#[test]\nfn t() {}\n"
	build := "# gazelle:resolve rust zed " + kept + "\n" + unitTestBuild("[]", "[\n\""+kept+"\",  # keep\n\""+replaced+"\",\n]", false)
	file, errs := generateUnitTest(t, false, "# gazelle:resolve rust zed "+replaced+"\n", source, tests, build)
	if len(errs) != 0 {
		t.Errorf("errors = %v", errs)
	}
	for _, r := range file.Rules {
		if got := r.AttrStrings("deps"); r.Kind() == testKind && !slices.Equal(got, []string{kept}) {
			t.Errorf("deps = %q, want only %s", got, kept)
		}
	}
}

func TestTestThatCompilesTheLibraryKeepsTheCrateOfItsPaths(t *testing.T) {
	const listed = "@tools//rand-0.9.1"
	source := "mod inner { pub mod zed {} }\npub fn g() { zed::make(); }\n#[cfg(test)]\nmod tests;\n"
	build := "# gazelle:resolve_regexp rust ^zed$ " + listed + "\n" + unitTestBuild("[\n\"@main//rand-0.9.1\",  # keep\n]", "[\""+listed+"\"]", false)
	file := mergeUnitTest(t, true, source, "#[test]\nfn t() {}\n", build)
	for _, r := range file.Rules {
		if got := r.AttrStrings("deps"); r.Kind() == testKind && !slices.Contains(got, listed) {
			t.Errorf("deps = %q, want %s in them", got, listed)
		}
	}
}

func TestCrateOfAPatternStaysNextToAKeptLabelOfTheLibrary(t *testing.T) {
	const listed = "@tools//rand-0.9.1"
	for name, c := range map[string]struct {
		line, source, tests string
		needsManifest       bool
	}{
		"a pattern and a path":                    {line: "resolve_regexp rust ^zed$", tests: "fn f() { zed::make(); }\n"},
		"a pattern and a path of the library too": {line: "resolve_regexp rust ^zed$", source: "pub fn g() { zed::make(); }\n", tests: "fn f() { zed::make(); }\n"},
		"a pattern and an import":                 {line: "resolve_regexp rust ^zed$", tests: "use zed::T;\n"},
		"a pattern for several names and a path":  {line: "resolve_regexp rust ^z.*$", tests: "fn f() { zed::make(); }\n"},
		"a pattern and a module of that name":     {line: "resolve_regexp rust ^zed$", source: "mod inner { pub mod zed {} }\n", tests: "fn f() { zed::make(); }\n", needsManifest: true},
		"a pattern and a module next to the test": {line: "resolve_regexp rust ^zed$", tests: "mod inner { pub mod zed {} }\nfn f() { zed::make(); }\n", needsManifest: true},
		"an exact name and a path":                {line: "resolve rust zed", tests: "fn f() { zed::make(); }\n"},
	} {
		for _, manifest := range []bool{false, true} {
			if c.needsManifest && !manifest {
				continue
			}
			for _, crateTest := range []bool{false, true} {
				t.Run(fmt.Sprintf("%s, manifest %t, crate test %t", name, manifest, crateTest), func(t *testing.T) {
					source, tests := c.source+"#[cfg(test)]\nmod tests;\n", c.tests+"#[test]\nfn t() {}\n"
					if crateTest {
						source = c.source + "#[cfg(test)]\nmod tests {\n" + tests + "}\n"
					}
					build := "# gazelle:" + c.line + " " + listed + "\n" + unitTestBuild("[\n\"@main//rand-0.9.1\",  # keep\n]", "[\""+listed+"\"]", crateTest)
					first := string(mergeUnitTest(t, manifest, source, tests, build).Format())
					file := mergeUnitTest(t, manifest, source, tests, first)
					if second := string(file.Format()); second != first {
						t.Errorf("the second run changed\n%s\nto\n%s", first, second)
					}
					provided := false
					for _, r := range file.Rules {
						provided = provided || (r.Kind() == testKind || crateTest) && slices.Contains(r.AttrStrings("deps"), listed)
					}
					if !provided {
						t.Errorf("the test has no %s in\n%s", listed, first)
					}
				})
			}
		}
	}
}

func TestCrateThatOnlyTheTestStillUsesMovesToTheTest(t *testing.T) {
	const (
		serde, zed = "@tools//serde_json", "@vendor//zed-1.0.9"
		older      = "@vendor//zed-1.0.8"
		olderLine  = "# gazelle:resolve rust old @vendor//zed-1.0.8\n"
	)
	for name, c := range map[string]struct {
		lines, tests, library, test string
		want                        []string
		ambiguous                   string
	}{
		"another hub":                         {tests: "use serde_json::V;\n", library: `["@tools//serde_json"]`, want: []string{serde}},
		"an import":                           {tests: "use zed::V;\n", library: `["@vendor//zed-1.0.9"]`, want: []string{zed}},
		"a path":                              {tests: "fn f() { zed::v(); }\n", library: `["@vendor//zed-1.0.9"]`, want: []string{zed}},
		"a crate that nothing uses":           {library: `["@vendor//zed-1.0.9"]`},
		"a removed version":                   {tests: "use serde_json::V;\n", library: `["@main//serde_json-0.9.0"]`, want: []string{"@main//serde_json"}},
		"a test with its own version":         {tests: "use zed::V;\n", library: `["@vendor//zed-1.0.9"]`, test: `"@vendor//zed-1.0.8"`, want: []string{older}},
		"a test with its own mapped version":  {lines: olderLine, tests: "use zed::V;\n", library: `["@vendor//zed-1.0.9"]`, test: `"@vendor//zed-1.0.8"`, want: []string{older}},
		"two versions":                        {tests: "use zed::V;\n", library: `["@vendor//zed-1.0.8", "@vendor//zed-1.0.9"]`, ambiguous: "[@vendor//zed-1.0.8, @vendor//zed-1.0.9]"},
		"two versions of which one is mapped": {lines: olderLine, tests: "use zed::V;\n", library: `["@vendor//zed-1.0.8", "@vendor//zed-1.0.9"]`, want: []string{zed}},
	} {
		for _, crateTest := range []bool{false, true} {
			t.Run(fmt.Sprintf("%s, crate test %t", name, crateTest), func(t *testing.T) {
				source, tests := "#[cfg(test)]\nmod tests;\n", c.tests+"#[test]\nfn t() {}\n"
				if crateTest {
					source = "#[cfg(test)]\nmod tests {\n" + tests + "}\n"
				}
				file, errs := generateUnitTest(t, false, c.lines, source, tests, unitTestBuild(c.library, "["+c.test+"]", crateTest))
				if c.ambiguous != "" {
					if len(errs) != 1 || errs[0].Kind != common.KindAmbiguousImport || !strings.Contains(errs[0].Message, c.ambiguous) {
						t.Errorf("errors = %v, want %q", errs, c.ambiguous)
					}
					return
				}
				if len(errs) != 0 {
					t.Fatalf("errors = %v", errs)
				}
				for _, r := range file.Rules {
					var want []string
					if r.Kind() == testKind {
						want = c.want
					}
					if got := r.AttrStrings("deps"); !slices.Equal(got, want) {
						t.Errorf("%s deps = %q, want %q", r.Name(), got, want)
					}
				}
			})
		}
	}
}

func TestUnlistedCrateWithAnotherNameGetsTheLineToAdd(t *testing.T) {
	const line = "# gazelle:resolve rust zed @vendor//zed-1.0.9"
	_, errs := generateUnitTest(t, false, "# gazelle:resolve rust old @vendor//zed-1.0.9\n", "use zed::X;\n#[cfg(test)]\nmod tests;\n", "#[test]\nfn t() {}\n", unitTestBuild("[]", "[]", false))
	if len(errs) != 2 {
		t.Fatalf("errors = %v, want one for each target", errs)
	}
	for _, err := range errs {
		if !strings.Contains(err.Message, line) {
			t.Errorf("error = %q, want %q in it", err.Message, line)
		}
	}
}

func unitTestBuild(library, test string, crateTest bool) string {
	attrs := `srcs = ["src/lib.rs", "src/tests.rs"], crate_root = "src/lib.rs"`
	if crateTest {
		attrs = `crate = ":gen"`
	}
	return fmt.Sprintf("rust_library(name = \"gen\", srcs = [\"src/lib.rs\"], crate_root = \"src/lib.rs\", deps = %s)\nrust_test(name = \"gen_test\", %s, deps = %s)\n", library, attrs, test)
}

func TestCrateTestKeepsACrateThatItsLibraryHasInASelect(t *testing.T) {
	const listed = "@tools//rand-0.8.5"
	source := "#[cfg(test)]\nmod tests {\nuse rand::Rng;\n#[test]\nfn t() {}\n}\n"
	for _, manifest := range []bool{false, true} {
		t.Run(fmt.Sprintf("manifest %t", manifest), func(t *testing.T) {
			build := unitTestBuild(`select({"//:x": ["@main//rand-0.8.5"], "//conditions:default": []})`, "[\""+listed+"\"]", true)
			first := string(mergeUnitTest(t, manifest, source, "", build).Format())
			file := mergeUnitTest(t, manifest, source, "", first)
			if second := string(file.Format()); second != first {
				t.Errorf("the second run changed\n%s\nto\n%s", first, second)
			}
			for _, r := range file.Rules {
				if got := r.AttrStrings("deps"); r.Kind() == testKind && !slices.Equal(got, []string{listed}) {
					t.Errorf("deps = %q, want %q", got, listed)
				}
			}
		})
	}
}

type generatedCrate struct{ label, name string }

type generatedLine struct {
	name    string
	pattern bool
	crate   generatedCrate
}

type generatedCase struct {
	manifest, crateTest bool
	parent, directives  []generatedLine
	library, test       generatedDeps
	source, tests       []string
}

type generatedDeps struct{ list, kept, branch []generatedCrate }

func (d generatedDeps) String() string {
	out := "[\n"
	for _, crate := range d.list {
		out += fmt.Sprintf("%q,\n", crate.label)
	}
	for _, crate := range d.kept {
		out += fmt.Sprintf("%q,  # keep\n", crate.label)
	}
	out += "]"
	for _, crate := range d.branch {
		out += fmt.Sprintf(" + select({\"//:x\": [%q], \"//conditions:default\": []})", crate.label)
	}
	return out
}

func generatedDirectives(lines []generatedLine) string {
	out := ""
	for _, line := range lines {
		if line.pattern {
			out += "# gazelle:resolve_regexp rust ^" + line.name + "$ " + line.crate.label + "\n"
		} else {
			out += "# gazelle:resolve rust " + line.name + " " + line.crate.label + "\n"
		}
	}
	return out
}

func (c generatedCase) mapped(name string) (generatedCrate, bool) {
	lines := slices.Concat(c.parent, c.directives)
	slices.Reverse(lines)
	for _, pattern := range []bool{false, true} {
		for _, line := range lines {
			if line.name == name && line.pattern == pattern {
				return line.crate, true
			}
		}
	}
	return generatedCrate{}, false
}

func (c generatedCase) provides(crate generatedCrate, name string) bool {
	comesFromManifest := c.manifest && (name == "rand" || name == "serde_json")
	if chosen, ok := c.mapped(name); ok && !comesFromManifest {
		return chosen.label == crate.label
	}
	return crate.name == name
}

func (c generatedCase) code() (source, tests string) {
	write := func(items []string) string {
		out := ""
		for i, item := range items {
			if name, isPath := strings.CutSuffix(item, "::"); isPath {
				out += fmt.Sprintf("pub fn f%d() { %s::make(); }\n", i, name)
			} else {
				out += "use " + item + "::Thing" + fmt.Sprint(i) + ";\n"
			}
		}
		return out
	}
	source, tests = write(c.source)+"#[cfg(test)]\nmod tests;\n", write(c.tests)+"#[test]\nfn t() {}\n"
	if c.crateTest {
		source = write(c.source) + "#[cfg(test)]\nmod tests {\n" + tests + "}\n"
	}
	return source, tests
}

const generatedUnitTestCases = 200

func TestGeneratedUnitTestsSettleInOneRunAndLoseNoCrate(t *testing.T) {
	random := rand.New(rand.NewPCG(20347, 1))
	settled := 0
	for i := range generatedUnitTestCases {
		if checkGeneratedUnitTest(t, random, i) {
			settled++
		}
	}
	if settled < generatedUnitTestCases/3 {
		t.Errorf("only %d of %d cases report no error", settled, generatedUnitTestCases)
	}
}

func FuzzGeneratedUnitTests(f *testing.F) {
	f.Add(uint64(4631))
	f.Add(uint64(8145))
	f.Add(uint64(9154))
	f.Add(uint64(9246))
	f.Add(uint64(10086))
	f.Add(uint64(12092))
	f.Add(uint64(0))
	f.Fuzz(func(t *testing.T, seed uint64) { checkGeneratedUnitTest(t, rand.New(rand.NewPCG(20347, seed)), 0) })
}

func randomGeneratedCase(random *rand.Rand) generatedCase {
	pool := []generatedCrate{
		{"@main//rand-0.8.5", "rand"},
		{"@main//rand-0.9.1", "rand"},
		{"@main//:rand-0.9.1", "rand"},
		{"@tools//rand-0.8.5", "rand"},
		{"@tools//rand-0.9.1", "rand"},
		{"@main//serde_json", "serde_json"},
		{"@tools//serde_json", "serde_json"},
		{"@vendor//zed-1.0.8", "zed"},
		{"@vendor//zed-1.0.9", "zed"},
	}
	some := func(most int) []generatedCrate {
		var out []generatedCrate
		for range random.IntN(most + 1) {
			if crate := pool[random.IntN(len(pool))]; !slices.Contains(out, crate) {
				out = append(out, crate)
			}
		}
		return out
	}
	lines := func() []generatedLine {
		var out []generatedLine
		for _, crate := range some(2) {
			out = append(out, generatedLine{name: []string{"rand", "zed", "old", "sj"}[random.IntN(4)], pattern: random.IntN(3) == 0, crate: crate})
		}
		return out
	}
	deps := func() generatedDeps {
		d := generatedDeps{list: some(2), kept: some(random.IntN(2)), branch: some(random.IntN(2))}
		d.list = slices.DeleteFunc(d.list, func(crate generatedCrate) bool { return slices.Contains(d.kept, crate) })
		return d
	}
	code := func() []string {
		var out []string
		for _, item := range []string{"rand", "rand::", "zed", "zed::", "old", "old::", "sj", "sj::", "serde_json", "serde_json::", "unknown_root::"} {
			if random.IntN(5) == 0 {
				out = append(out, item)
			}
		}
		return out
	}
	return generatedCase{
		manifest: random.IntN(2) == 0, crateTest: random.IntN(2) == 0,
		parent: lines(), directives: lines(), library: deps(), test: deps(), source: code(), tests: code(),
	}
}

func checkGeneratedUnitTest(t *testing.T, random *rand.Rand, i int) bool {
	t.Helper()
	c := randomGeneratedCase(random)
	source, tests := c.code()
	build := generatedDirectives(c.directives) + unitTestBuild(c.library.String(), c.test.String(), c.crateTest)
	file, errs, directives := trackUnitTest(t, c.manifest, generatedDirectives(c.parent), source, tests, build)
	for _, name := range c.rejectedCrates(errs) {
		t.Errorf("case %d: %+v\nrejects %s, which is listed; errors = %v", i, c, name, errs)
	}
	for _, wrong := range c.wrongChoices(file, errs) {
		t.Errorf("case %d: %+v\n%s; errors = %v; from\n%s\nto\n%s", i, c, wrong, errs, build, file.Format())
	}
	if len(errs) != 0 {
		return false
	}
	first := string(file.Format())
	if parent, own := withoutUnused(c.parent, directives[:len(c.parent)]), withoutUnused(c.directives, directives[len(c.parent):]); len(parent)+len(own) < len(directives) {
		without, withoutErrs := generateUnitTest(t, c.manifest, generatedDirectives(parent), source, tests, generatedDirectives(own)+unitTestBuild(c.library.String(), c.test.String(), c.crateTest))
		if got, want := formatRules(t, without), formatRules(t, file); got != want || len(withoutErrs) != 0 {
			t.Errorf("case %d: %+v\nwithout the unused lines, generate reports %v and gives\n%s\nbut with them\n%s", i, c, withoutErrs, got, want)
		}
	}
	again, errs := generateUnitTest(t, c.manifest, generatedDirectives(c.parent), source, tests, first)
	if second := string(again.Format()); second != first || len(errs) != 0 {
		t.Errorf("case %d: %+v\nthe second run reports %v and changed\n%s\nto\n%s", i, c, errs, first, second)
	}
	if !c.manifest && !c.crateTest {
		paths := c
		paths.source, paths.tests = asPaths(c.source), asPaths(c.tests)
		librarySource, testSource := paths.code()
		byPath, pathErrs := generateUnitTest(t, c.manifest, generatedDirectives(c.parent), librarySource, testSource, build)
		if got := string(byPath.Format()); got != first || len(pathErrs) != 0 {
			t.Errorf("case %d: %+v\npaths report %v and give\n%s\nbut imports give\n%s", i, c, pathErrs, got, first)
		}
	}
	for _, lost := range c.lostCrates(file) {
		t.Errorf("case %d: %+v\n%s without an error; from\n%s\nto\n%s", i, c, lost, build, first)
	}
	return true
}

func withoutUnused(lines []generatedLine, directives []*common.DirectiveLine) []generatedLine {
	var used []generatedLine
	for i, line := range lines {
		if directives[i].Used() {
			used = append(used, line)
		}
	}
	return used
}

func formatRules(t *testing.T, file *rule.File) string {
	t.Helper()
	sorted, err := bzl.ParseBuild("BUILD.bazel", file.Format())
	if err != nil {
		t.Fatal(err)
	}
	bzl.Rewrite(sorted)
	var rules strings.Builder
	for _, r := range sorted.Rules("") {
		for _, key := range r.AttrKeys() {
			fmt.Fprintf(&rules, "%s.%s = %s\n", r.Name(), key, bzl.FormatString(r.Attr(key)))
		}
	}
	return rules.String()
}

func asPaths(code []string) []string {
	var paths []string
	for _, item := range code {
		if path := strings.TrimSuffix(item, "::") + "::"; !slices.Contains(paths, path) {
			paths = append(paths, path)
		}
	}
	return paths
}

func (c generatedCase) rejectedCrates(errs []common.GenerationError) []string {
	if c.manifest {
		return nil
	}
	var rejected []string
	for _, err := range errs {
		listed := slices.Concat(c.library.list, c.library.kept)
		if strings.Contains(err.Message, ":gen_test: ") {
			listed = slices.Concat(listed, c.test.list, c.test.kept, c.test.branch)
		} else {
			listed = slices.Concat(listed, c.library.branch)
		}
		if err.Kind == common.KindUnresolvedImport && slices.ContainsFunc(listed, func(crate generatedCrate) bool { return crate.name == err.Import }) {
			rejected = append(rejected, err.Import)
		}
	}
	return rejected
}

func (c generatedCase) depsLeft(file *rule.File) (left map[string][]string, calls map[string]bool) {
	left, calls = make(map[string][]string), make(map[string]bool)
	for _, r := range file.Rules {
		hand := splitDeps(file, r.Attr("deps"))
		left[r.Kind()] = hand.fixedLabels(file)
		for _, item := range hand.items {
			left[r.Kind()] = append(left[r.Kind()], item.Value)
		}
		calls[r.Kind()] = hand.call != nil
	}
	return left, calls
}

func crateOfLabel(label string) generatedCrate {
	return generatedCrate{label, cratePackage(label[strings.LastIndexAny(label, ":/")+1:])}
}

func (c generatedCase) wrongChoices(file *rule.File, errs []common.GenerationError) []string {
	if c.manifest {
		return nil
	}
	left, _ := c.depsLeft(file)
	reachesTest := left[libraryKind]
	if !c.crateTest {
		reachesTest = nil
		for _, r := range file.Rules {
			if r.Kind() == libraryKind {
				for _, item := range splitDeps(file, r.Attr("deps")).items {
					reachesTest = append(reachesTest, item.Value)
				}
			}
		}
	}
	spelled := func(label string) string { return strings.ReplaceAll(label, "//:", "//") }
	everything := slices.Concat(c.source, c.tests)
	lines := slices.Concat(c.parent, c.directives)
	reports := func(kind, name, problem string) bool {
		return slices.ContainsFunc(errs, func(err common.GenerationError) bool {
			return (problem == "" || err.Kind == problem) && err.Import == name && strings.Contains(err.Message, ":gen_test: ") == (kind == testKind)
		})
	}
	var wrong []string
	for kind, code := range map[string][]string{libraryKind: c.source, testKind: everything} {
		own, uses := c.library, c.source
		if kind == testKind {
			own, uses = c.test, everything
		}
		pool := slices.Concat(own.list, own.kept, own.branch)
		available := left[kind]
		if kind == testKind {
			for _, label := range reachesTest {
				pool = append(pool, crateOfLabel(label))
			}
			available = slices.Concat(available, reachesTest)
		}
		hasAnotherName := func(crate generatedCrate, isUsed bool) bool {
			return slices.ContainsFunc(lines, func(line generatedLine) bool {
				if line.name == crate.name || spelled(line.crate.label) != spelled(crate.label) {
					return false
				}
				chosen, _ := c.mapped(line.name)
				isLive := spelled(chosen.label) == spelled(crate.label)
				if isUsed {
					return isLive && (slices.Contains(uses, line.name) || slices.Contains(uses, line.name+"::"))
				}
				return isLive || line.pattern
			})
		}
		for _, item := range code {
			name := strings.TrimSuffix(item, "::")
			if _, isMapped := c.mapped(name); isMapped || kind == testKind && reports(libraryKind, name, "") {
				continue
			}
			isInLibrary := slices.Contains(c.source, name) || slices.Contains(c.source, name+"::")
			if kind == testKind && c.crateTest && !slices.Contains(c.tests, name) && (isInLibrary || !slices.Contains(c.tests, name+"::")) {
				continue
			}
			preferred := func(crates []generatedCrate) []string {
				var free, unnamed []string
				for _, crate := range crates {
					label := spelled(crate.label)
					if crate.name != name || slices.Contains(free, label) || hasAnotherName(crate, true) {
						continue
					}
					free = append(free, label)
					if !hasAnotherName(crate, false) {
						unnamed = append(unnamed, label)
					}
				}
				if len(unnamed) > 0 {
					return unnamed
				}
				return free
			}
			choice := preferred(pool)
			isDropped := kind == testKind && len(choice) == 0
			if isDropped {
				choice = preferred(c.library.list)
			}
			isAmbiguous := reports(kind, name, common.KindAmbiguousImport)
			isFixed := !slices.ContainsFunc(choice, func(label string) bool {
				return !slices.ContainsFunc(own.branch, func(crate generatedCrate) bool { return spelled(crate.label) == label })
			})
			switch {
			case len(choice) == 1 && isAmbiguous:
				wrong = append(wrong, fmt.Sprintf("%s calls %s ambiguous, want %s", kind, name, choice[0]))
			case len(choice) == 1 && !slices.ContainsFunc(available, func(label string) bool { return spelled(label) == choice[0] }):
				wrong = append(wrong, fmt.Sprintf("%s has %q for %s, want %s", kind, available, name, choice[0]))
			case len(choice) > 1 && (kind == libraryKind || isDropped) && !isAmbiguous && !isFixed:
				wrong = append(wrong, fmt.Sprintf("%s chooses silently for %s, want an error for %q", kind, name, choice))
			}
		}
	}
	return wrong
}

func (c generatedCase) lostCrates(file *rule.File) []string {
	left, calls := c.depsLeft(file)
	if c.crateTest {
		left[testKind] = append(left[testKind], left[libraryKind]...)
		calls[testKind] = calls[testKind] || calls[libraryKind]
	}
	var lost []string
	for kind, before := range map[string]generatedDeps{libraryKind: c.library, testKind: c.test} {
		code := c.source
		if kind == testKind {
			code = c.tests
			if !c.crateTest {
				code = slices.Concat(c.source, c.tests)
			}
		}
		for _, dep := range slices.Concat(before.kept, before.branch) {
			if !slices.Contains(left[kind], dep.label) {
				lost = append(lost, fmt.Sprintf("%s lost the fixed %s", kind, dep.label))
			}
		}
		for _, dep := range before.list {
			if slices.Contains(left[kind], dep.label) {
				continue
			}
			successor := calls[kind] || slices.ContainsFunc(left[kind], func(label string) bool { return crateOfLabel(label).name == dep.name })
			if c.manifest && !successor && !strings.HasPrefix(dep.label, "@main//") {
				lost = append(lost, fmt.Sprintf("%s lost %s", kind, dep.label))
			}
			listed := slices.Concat(before.list, before.kept, before.branch)
			if kind == testKind {
				listed = slices.Concat(listed, c.library.list)
			}
			chosen := slices.ContainsFunc(listed, func(other generatedCrate) bool {
				return other.name == dep.name && slices.Contains(left[kind], other.label)
			}) || kind == testKind && slices.ContainsFunc(left[libraryKind], func(label string) bool { return crateOfLabel(label).name == dep.name })
			for _, item := range code {
				name := strings.TrimSuffix(item, "::")
				if _, isMapped := c.mapped(name); !c.manifest && !isMapped && dep.name == name && !chosen {
					lost = append(lost, fmt.Sprintf("%s lost %s to a crate that nobody listed", kind, dep.label))
				}
				if c.provides(dep, name) && !calls[kind] && !slices.ContainsFunc(left[kind], func(label string) bool { return c.provides(crateOfLabel(label), name) }) {
					lost = append(lost, fmt.Sprintf("%s lost %s, which provides %s", kind, dep.label, name))
				}
			}
		}
	}
	return lost
}

func TestUnitTestFindsItsLibraryByEveryLabelOfTheSamePackage(t *testing.T) {
	file := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	library := rule.NewRule(libraryKind, "thing")
	for _, ref := range []string{":thing", "//pkg:thing", "thing"} {
		test := rule.NewRule(testKind, "thing_test")
		test.SetAttr("crate", ref)
		if found := testedBy(file, []*rule.Rule{library}, test, nil); found == nil || found.made != library {
			t.Errorf("testedBy with crate %q = %v, want the library", ref, found)
		}
		if !hasUnitTestName(file, test) {
			t.Errorf("hasUnitTestName with crate %q = false", ref)
		}
	}
}
