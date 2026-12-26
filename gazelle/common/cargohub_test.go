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
			want: []CargoHub{{Name: "a", Repo: "a", Lock: "Cargo.lock", Workspace: ""}, {Name: "b", Repo: "my_b", Lock: "locks/b.lock", Workspace: "sub/b"}},
		},
		"renamed in a dictionary": {
			module: crate + `crate.from_cargo(name = "hub", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, **{"my_hub": "hub"})
`,
			want: []CargoHub{{Name: "hub", Repo: "my_hub", Lock: "Cargo.lock", Workspace: ""}},
		},
		"default name": {
			module: crate + `crate.from_cargo(cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "crates")
`,
			want: []CargoHub{{Name: "crates", Repo: "crates", Lock: "Cargo.lock", Workspace: ""}},
		},
		"not imported": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(other, "a")
`,
			want: []CargoHub{{Name: "a", Repo: "", Lock: "Cargo.lock", Workspace: ""}},
		},
		"extension of rules_dx under another repo name": {
			module: `bazel_dep(name = "rules_dx", version = "1", repo_name = "dx")
cargo = use_extension(extension_bzl_file = "@dx//rust:extensions.bzl", extension_name = "cargo")
cargo.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(cargo, "a")
`,
			want: []CargoHub{{Name: "a", Repo: "a", Lock: "Cargo.lock", Workspace: ""}},
		},
		"included file": {
			module: `include("//rust:rust.MODULE.bazel")
`,
			files: map[string]string{"rust/rust.MODULE.bazel": crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, "a")
`},
			want: []CargoHub{{Name: "a", Repo: "a", Lock: "Cargo.lock", Workspace: ""}},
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
		"computed import": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
use_repo(crate, **REPOS)
`,
			want: []CargoHub{{Name: "a", Lock: "Cargo.lock", unread: "@a provides it, but the use_repo at MODULE.bazel:3 has names that are not string literals; write the strings there"}},
		},
		"no lock": {
			module: crate + `crate.from_cargo(name = "a", cargo_toml = "//:Cargo.toml")
`,
			failure: "MODULE.bazel:2: crate.from_cargo has no cargo_lock; add it",
		},
		"extension passed on": {
			module: crate + `declare(crate)
`,
			failure: "MODULE.bazel:2: cannot read this use of crate; write its tags as crate.<tag>(...)",
		},
		"computed name": {
			module: crate + `crate.from_cargo(name = NAME, cargo_lock = "//:Cargo.lock", cargo_toml = "//:Cargo.toml")
`,
			failure: "MODULE.bazel:2: cannot read name of crate.from_cargo, which is not a string literal; write the string there",
		},
		"computed lock": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:" + LOCK, cargo_toml = "//:Cargo.toml")
`,
			failure: "MODULE.bazel:2: cannot read cargo_lock of crate.from_cargo, which is not a string literal; write the string there",
		},
		"unpacked arguments": {
			module: crate + `crate.from_cargo(name = "a", cargo_lock = "//:Cargo.lock", **ARGS)
`,
			failure: "MODULE.bazel:2: cannot read cargo_toml of crate.from_cargo, which is not a string literal; write the string there",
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
