package rust

import (
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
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
