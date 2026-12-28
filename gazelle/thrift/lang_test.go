package thrift

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestParseImports(t *testing.T) {
	got := ParseImports([]byte("include \"b.thrift\"\n// include \"skipped.thrift\"\n# include \"hash.thrift\"\ninclude 'a/c.thrift' include \"d.thrift\"\ncpp_include \"skipped.h\"\nconst string C = \"/* # include \"\ninclude \"e.thrift\"\n/**/\nstruct S {}\n"))
	want := []string{"a/c.thrift", "b.thrift", "d.thrift", "e.thrift"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}

func TestBindings(t *testing.T) {
	fixture.CheckBindings(t, NewLanguage, LibraryKind, "user.thrift", map[string]string{
		"MODULE.bazel":           "bazel_dep(name = \"rules_cc\")\nbazel_dep(name = \"rules_java\")\nbazel_dep(name = \"rules_dx\")\ncargo = use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")\ncargo.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuse_repo(cargo, \"crates\")\n",
		"tests/demo/user.thrift": "struct User {}\n",
	})
}

func TestAMavenSetAloneGeneratesTheJavaLibrary(t *testing.T) {
	fixture.Rerun(t, NewLanguage, "",
		fixture.Step{
			Write: map[string]string{
				"../../MODULE.bazel": "maven = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\")\nmaven.install(lock_file = \"//:maven_install.json\")\nuse_repo(maven, \"maven\")\n",
				"user.thrift":        "struct User {}\n",
			},
			Want: map[string]string{"demo_thrift_java.deps": `[":demo_thrift"]`},
		},
	)
}
