package common

import (
	"os"
	"path/filepath"
	"slices"
	"testing"
)

func TestCargoHubs(t *testing.T) {
	const crate = `crate = use_extension("@rules_rs//rs:extensions.bzl", "crate")
`
	for name, c := range map[string]struct {
		module, failure string
		files           map[string]string
		want            []CargoHub
	}{
		"no hub": {module: crate},
		"two hubs, one renamed": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
crate.from_cargo(name = "b", cargo_lock = "//locks:b.lock", cargo_toml = "@@//sub/b:Cargo.toml")
use_repo(crate, "a", my_b = "b")
`,
			want: []CargoHub{{"a", "a", "Cargo.lock", ""}, {"b", "my_b", "locks/b.lock", "sub/b"}},
		},
		"default name": {
			module: crate + `crate.from_cargo(cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "crates")
`,
			want: []CargoHub{{"crates", "crates", "Cargo.lock", ""}},
		},
		"not imported": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(other, "a")
`,
			want: []CargoHub{{"a", "", "Cargo.lock", ""}},
		},
		"extension of rules_dx under another repo name": {
			module: `bazel_dep(name = "rules_dx", version = "1", repo_name = "dx")
cargo = use_extension(extension_bzl_file = "@dx//rust:extensions.bzl", extension_name = "cargo")
cargo.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(cargo, "a")
`,
			want: []CargoHub{{"a", "a", "Cargo.lock", ""}},
		},
		"included file": {
			module: `include("//rust:rust.MODULE.bazel")
`,
			files: map[string]string{"rust/rust.MODULE.bazel": crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "a")
`},
			want: []CargoHub{{"a", "a", "Cargo.lock", ""}},
		},
		"other extension": {
			module: `crate = use_extension("@rules_rust//crate_universe:extensions.bzl", "crate")
crate.from_cargo(name = "a", cargo_lockfile = "//:Cargo.lock", manifests = ["//:Cargo.toml"])
use_repo(crate, "a")
`,
		},
		"workspace of another module": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "@x//:Cargo.lock", cargo_toml = "@x//:Cargo.toml")
`,
		},
		"computed name": {
			module: crate + `crate.from_cargo(name = NAME, cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
`,
			failure: "the from_cargo tag at line 2 of the module file needs name, cargo_lock and cargo_toml as plain strings",
		},
		"computed lock": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:" + LOCK, cargo_toml = "//:Cargo.toml")
`,
			failure: "the from_cargo tag at line 2 of the module file needs name, cargo_lock and cargo_toml as plain strings",
		},
		"unpacked arguments": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml", **ARGS)
`,
			failure: "the from_cargo tag at line 2 of the module file needs name, cargo_lock and cargo_toml as plain strings",
		},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			write := func(file, content string) {
				target := filepath.Join(root, file)
				if err := os.MkdirAll(filepath.Dir(target), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(target, []byte(content), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			write("MODULE.bazel", c.module)
			for file, content := range c.files {
				write(file, content)
			}
			got, err := CargoHubs(root)
			message := ""
			if err != nil {
				message = err.Error()
			}
			if message != c.failure || !slices.Equal(got, c.want) {
				t.Errorf("hubs = %+v, error %q; want %+v, error %q", got, message, c.want, c.failure)
			}
		})
	}
}
