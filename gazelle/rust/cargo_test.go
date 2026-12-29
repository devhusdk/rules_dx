package rust

import (
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func nothingExcluded(string) bool { return false }

func cargoTargetsOf(source string) (*cargoManifest, error) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte(source))
	if err == nil {
		err = manifest.withImplicitTargets(nil, "", nothingExcluded)
	}
	return manifest, err
}

func TestParseCargoManifest(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte(`
[package]
name = "demo-app"
edition = "2024"

[dependencies]
serde-json = "1"
renamed = { package = "actual-crate", version = "1" }

[dev-dependencies]
tempfile = "3"

[lib]
name = "demo_core"
path = "src/core.rs"

[[bin]]
name = "demo"
path = "cmd/demo.rs"

[[test]]
name = "integration-fast"
path = "spec/fast.rs"
harness = false
`))
	if err != nil {
		t.Fatal(err)
	}
	if manifest.packageName != "demo-app" || manifest.edition != "2024" || len(manifest.targets) != 3 {
		t.Fatalf("manifest = %+v", manifest)
	}
	if target := manifest.targets[2]; target.name != "integration_fast" || target.path != "spec/fast.rs" || target.harness {
		t.Errorf("test target = %+v", target)
	}
	if !manifest.normalDeps["serde_json"].external || !manifest.normalDeps["renamed"].external || !manifest.devDeps["tempfile"].external {
		t.Errorf("dependency scopes = normal %v dev %v", manifest.normalDeps, manifest.devDeps)
	}
}

func TestParseCargoDefaults(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\" # comment\n"))
	if err != nil {
		t.Fatal(err)
	}
	if len(manifest.targets) != 0 || manifest.edition != "2015" {
		t.Fatalf("defaults = %+v", manifest)
	}
	if withErr := manifest.withImplicitTargets(map[string]bool{"src/lib.rs": true}, "", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if len(manifest.targets) != 1 || manifest.targets[0].path != "src/lib.rs" {
		t.Errorf("implicit defaults = %+v", manifest.targets)
	}
}

func TestCargoUnderscoreKeysAreNamed(t *testing.T) {
	cases := map[string]string{
		"[dev_dependencies]\nserde = \"1\"\n":                   "write dev-dependencies",
		"[build_dependencies]\ncc = \"1\"\n":                    "write build-dependencies",
		"[target.'cfg(unix)'.dev_dependencies]\nlibc = \"1\"\n": "write dev-dependencies",
		"[lib]\nproc_macro = true\n":                            "write proc-macro",
		"[[example]]\nname = \"e\"\ncrate_type = [\"rlib\"]\n":  "write crate-type",
	}
	for body, want := range cases {
		source := "[package]\nname = \"demo\"\n" + body
		if _, err := cargoTargetsOf(source); err == nil || !strings.Contains(err.Error(), want) {
			t.Errorf("%q: got %v, want %q", source, err, want)
		}
	}
}

func TestParseCargoFailsClosed(t *testing.T) {
	cases := []string{
		"[package]\nedition = \"2021\"\n",
		"[package]\nname = \"demo\"\n[[test]]\nname = \"x\"\nrequired-features = [\"slow\"]\n",
		"[package]\nname = \"demo\"\n[[bin]]\nname = \"same\"\n[[bin]]\nname = \"same\"\n",
		"[package]\nname = demo\n",
		"[package]\nname = \"demo\"\n[[test]]\nname = \"x\"\nharness = maybe\n",
		"[package]\nname = \"demo\"\n[lib]\nname = 1\n",
		"[package]\nname = \"demo\"\nnot-an-assignment\n",
		"[package]\nname = \"demo\"\nversion = 1\n",
		"[package]\nname = \"demo\"\nbuild = 42\n",
		"[package]\nname = \"demo\"\n[[example]]\nname = \"e\"\ntest = maybe\n",
		"[package]\nname = \"demo\"\n[[bin]]\nname = \"b\"\ntest = maybe\n",
		"[package]\nname = \"demo\"\n[[bench]]\nname = \"b\"\nbench = maybe\n",
		"[package]\nname = \"demo\"\n[[bin]]\nname = \"b\"\ncrate-type = [\"rlib\"]\n",
		"[package]\nname = \"demo\"\n[lib]\ncrate-type = 42\n",
		"[package]\nname = \"demo\"\n[lib]\ncrate-type = [42]\n",
		"[package]\nname = \"demo\"\n[[bin]]\nname = \"b\"\nproc-macro = true\n",
		"[package]\nname = \"demo\"\n[lib]\nproc-macro = maybe\n",
		"[package]\nname = \"demo\"\n[[bin]]\nname = \"b\"\nrequired-features = 42\n",
		"[package]\nname = \"---\"\n",
		"[package]\nname = \"café\"\n",
		"[package]\nname = \"demo\"\n[lib]\nname = \"a.b\"\n",
		"[package]\nname = \"demo\"\n[dependencies]\n\"a.b\" = \"1\"\n",
		"[package]\nname = \"demo\"\n[[example]]\n",
	}
	for _, source := range cases {
		if _, err := cargoTargetsOf(source); err == nil {
			t.Errorf("expected failure for %q", source)
		} else if !strings.Contains(err.Error(), "Cargo") && !strings.Contains(err.Error(), "package") {
			t.Errorf("missing context: %v", err)
		}
	}
}

func TestCargoCommentAndStringErrors(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = 'demo'\nversion = '0.1.0'\n"))
	if err != nil || manifest.packageName != "demo" || manifest.version != "0.1.0" {
		t.Errorf("literal package = %+v, %v", manifest, err)
	}
}

func TestCargoImplicitTargetsKeepCargoCrateName(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"a--b\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if withErr := manifest.withImplicitTargets(map[string]bool{"src/lib.rs": true, "src/main.rs": true}, "", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	lib, bin := manifest.targets[0], manifest.targets[1]
	if lib.name != "a_b_lib" || lib.crate() != "a__b" || bin.name != "a_b" || bin.crate() != "a__b" {
		t.Errorf("a--b targets = %+v", manifest.targets)
	}
}

func TestCargoImplicitTargets(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo-app\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	files := map[string]bool{
		"crates/app/src/lib.rs":          true,
		"crates/app/src/main.rs":         true,
		"crates/app/tests/smoke.rs":      true,
		"crates/app/tests/common/mod.rs": true,
	}
	if withErr := manifest.withImplicitTargets(files, "crates/app", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if len(manifest.targets) != 3 || manifest.targets[1].kind != binaryKind || manifest.targets[2].name != "smoke_test" {
		t.Errorf("implicit targets = %+v", manifest.targets)
	}
	lib, bin := manifest.targets[0], manifest.targets[1]
	if lib.kind != libraryKind || lib.name != "demo_app_lib" || lib.crate() != "demo_app" {
		t.Errorf("implicit lib = %+v", lib)
	}
	if bin.name != "demo_app" || bin.crate() != "demo_app" {
		t.Errorf("implicit bin = %+v", bin)
	}
	for _, file := range []string{"pkg/src/lib.rs", "pkg/src/main.rs"} {
		single, parseErr := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo-app\"\n"))
		if parseErr != nil {
			t.Fatal(parseErr)
		}
		if withErr := single.withImplicitTargets(map[string]bool{file: true}, "pkg", nothingExcluded); withErr != nil {
			t.Fatal(withErr)
		}
		if len(single.targets) != 1 || single.targets[0].name != "demo_app" || single.targets[0].crate() != "demo_app" {
			t.Errorf("%s implicit targets = %+v", file, single.targets)
		}
	}
}

func TestCargoImplicitTargetsSorted(t *testing.T) {
	files := map[string]bool{
		"pkg/src/lib.rs":          true,
		"pkg/tests/zeta.rs":       true,
		"pkg/tests/alpha.rs":      true,
		"pkg/tests/mid.rs":        true,
		"pkg/tests/beta.rs":       true,
		"pkg/tests/common/mod.rs": true,
		"pkg/tests/sub/x.rs":      true,
	}
	want := []string{"alpha_test", "beta_test", "mid_test", "zeta_test"}
	for run := range 50 {
		manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n"))
		if err != nil {
			t.Fatal(err)
		}
		if withErr := manifest.withImplicitTargets(files, "pkg", nothingExcluded); withErr != nil {
			t.Fatal(withErr)
		}
		if len(manifest.targets) != 1+len(want) || manifest.targets[0].kind != libraryKind {
			t.Fatalf("run %d: targets = %+v", run, manifest.targets)
		}
		var got []string
		for _, target := range manifest.targets[1:] {
			got = append(got, target.name)
		}
		if strings.Join(got, ",") != strings.Join(want, ",") {
			t.Fatalf("run %d: test order = %v, want %v", run, got, want)
		}
	}
}

func TestCargoTargetRoots(t *testing.T) {
	const modern = "[package]\nname = \"app\"\nedition = \"2024\"\n"
	const legacy = "[package]\nname = \"app\"\n"
	const off = "autolib = false\nautobins = false\nautotests = false\nautoexamples = false\n"
	all := []string{
		"src/lib.rs", "src/main.rs",
		"src/bin/my-tool.rs", "src/bin/multi/main.rs", "src/bin/multi/util.rs", "src/bin/helpers/x.rs", "src/bin/.hidden.rs",
		"tests/smoke.rs", "tests/suite/main.rs", "tests/common/mod.rs",
		"examples/show.rs", "examples/big/main.rs",
	}
	cases := []struct {
		name, manifest string
		files, want    []string
	}{
		{"discovered", modern, all, []string{
			"rust_library app_lib src/lib.rs",
			"rust_binary app src/main.rs", "rust_binary multi src/bin/multi/main.rs", "rust_binary my_tool src/bin/my-tool.rs",
			"rust_test smoke_test tests/smoke.rs", "rust_test suite_test tests/suite/main.rs",
			"example big_example examples/big/main.rs", "example show_example examples/show.rs",
		}},
		{"switched off", modern + off, all, nil},
		{"declared next to discovered", modern + "[[bin]]\nname = \"multi\"\n[[test]]\nname = \"smoke\"\npath = \"spec/smoke.rs\"\n[[example]]\nname = \"big\"\n", all, []string{
			"rust_binary multi src/bin/multi/main.rs", "rust_test smoke spec/smoke.rs", "example big_example examples/big/main.rs",
			"rust_library app_lib src/lib.rs",
			"rust_binary app src/main.rs", "rust_binary my_tool src/bin/my-tool.rs",
			"rust_test suite_test tests/suite/main.rs",
			"example show_example examples/show.rs",
		}},
		{"declared with discovery off", modern + off + "[[bin]]\nname = \"my-tool\"\n", all, []string{"rust_binary my_tool src/bin/my-tool.rs"}},
		{"renamed by path", modern + "[[bin]]\nname = \"renamed\"\npath = \"src/bin/my-tool.rs\"\n", []string{"src/bin/my-tool.rs"}, []string{"rust_binary renamed src/bin/my-tool.rs"}},
		{"a named library elsewhere", modern + "autolib = true\nautobins = false\nautotests = false\nautoexamples = false\n[lib]\nname = \"core\"\npath = \"src/core.rs\"\n", append([]string{"src/core.rs"}, all...), []string{"rust_library core src/core.rs"}},
		{"no root", modern + "[[bin]]\nname = \"gone\"\n", nil, []string{"rust_binary gone src/bin/gone.rs"}},
		{"2015 edition declares all of a kind", legacy + "[lib]\n[[bin]]\nname = \"tool\"\n[[test]]\nname = \"smoke\"\n", all, []string{
			"rust_library app src/lib.rs", "rust_binary tool src/main.rs", "rust_test smoke tests/smoke.rs",
			"example big_example examples/big/main.rs", "example show_example examples/show.rs",
		}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			manifest, err := parseCargoManifest("Cargo.toml", []byte(tc.manifest))
			if err != nil {
				t.Fatal(err)
			}
			files := make(map[string]bool)
			for _, file := range tc.files {
				files["pkg/"+file] = true
			}
			manifest.resolvePaths(func(name string) bool { return files["pkg/"+name] })
			if withErr := manifest.withImplicitTargets(files, "pkg", nothingExcluded); withErr != nil {
				t.Fatal(withErr)
			}
			var got []string
			for _, target := range manifest.targets {
				got = append(got, target.kind+" "+target.name+" "+target.path)
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("targets = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestCargoImplicitTargetFailures(t *testing.T) {
	manifest := &cargoManifest{targets: []cargoTarget{
		{kind: libraryKind, name: "same", path: "src/lib.rs"},
		{kind: binaryKind, name: "same", path: "src/main.rs"},
	}}
	if err := manifest.validateTargetClaims(); err == nil {
		t.Error("duplicate target name accepted")
	}
	manifest.targets[1].name = "other"
	manifest.targets[1].path = "src/lib.rs"
	if err := manifest.validateTargetClaims(); err == nil {
		t.Error("duplicate target path accepted")
	}
	manifest = &cargoManifest{packageName: "app"}
	if err := manifest.withImplicitTargets(map[string]bool{"pkg/tests/---.rs": true}, "pkg", nothingExcluded); err == nil {
		t.Error("invalid implicit test name accepted")
	}
	manifest = &cargoManifest{packageName: "---"}
	if err := manifest.withImplicitTargets(map[string]bool{"pkg/src/lib.rs": true}, "pkg", nothingExcluded); err == nil {
		t.Error("invalid implicit package name accepted")
	}
	manifest = &cargoManifest{packageName: "app"}
	if err := manifest.withImplicitTargets(map[string]bool{"pkg/src/lib.rs": true}, "pkg", nothingExcluded); err != nil || len(manifest.targets) != 1 {
		t.Errorf("direct implicit library = %+v, %v", manifest.targets, err)
	}
}

func TestCargoLibBinDisambiguation(t *testing.T) {
	manifest, err := cargoTargetsOf("[package]\nname = \"demo\"\n[lib]\nname = \"demo\"\npath = \"src/lib.rs\"\n[[bin]]\nname = \"demo\"\npath = \"src/main.rs\"\n")
	if err != nil {
		t.Fatal(err)
	}
	if len(manifest.targets) != 2 || manifest.targets[0].name != "demo_lib" || manifest.targets[0].crate() != "demo" || manifest.targets[1].name != "demo" {
		t.Errorf("explicit lib/bin targets = %+v", manifest.targets)
	}
	implicit := &cargoManifest{packageName: "app"}
	files := map[string]bool{"pkg/src/lib.rs": true, "pkg/src/main.rs": true}
	if withErr := implicit.withImplicitTargets(files, "pkg", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if len(implicit.targets) != 2 || implicit.targets[0].name != "app_lib" || implicit.targets[0].crate() != "app" || implicit.targets[1].name != "app" {
		t.Errorf("implicit lib/bin targets = %+v", implicit.targets)
	}
	solo, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"solo\"\n[lib]\nname = \"solo\"\npath = \"src/lib.rs\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if len(solo.targets) != 1 || solo.targets[0].name != "solo" || solo.targets[0].crate() != "solo" {
		t.Errorf("solo library targets = %+v", solo.targets)
	}
}

func TestCargoBinOnlyHasNoPhantomLib(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"worker\"\n[[bin]]\nname = \"worker\"\npath = \"src/main.rs\"\n[dependencies]\napi = { path = \"../api\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	if len(manifest.targets) != 1 || manifest.targets[0].kind != binaryKind || manifest.targets[0].name != "worker" {
		t.Fatalf("bin-only targets = %+v", manifest.targets)
	}
	if withErr := manifest.withImplicitTargets(map[string]bool{"crates/worker/src/main.rs": true}, "crates/worker", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if len(manifest.targets) != 1 || manifest.targets[0].kind != binaryKind {
		t.Fatalf("bin-only implicit targets = %+v", manifest.targets)
	}
	if got := siblingLib(manifest); got != nil {
		t.Errorf("siblingLib(bin-only) = %+v, want nil", got)
	}
}

func TestSiblingLib(t *testing.T) {
	withLib := &cargoManifest{targets: []cargoTarget{{kind: libraryKind, name: "demo_lib"}, {kind: binaryKind, name: "demo"}}}
	if got := siblingLib(withLib); got == nil || got.name != "demo_lib" {
		t.Errorf("siblingLib with library = %+v, want demo_lib", got)
	}
	binOnly := &cargoManifest{targets: []cargoTarget{{kind: binaryKind, name: "tool"}}}
	if got := siblingLib(binOnly); got != nil {
		t.Errorf("siblingLib without library = %+v, want nil", got)
	}
}

func TestParseCargoExamplesBenches(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte(`[package]
name = "shapes"
version = "0.3.0"

[lib]
name = "shapes_lib"
path = "source/lib.rs"

[[example]]
name = "demo"
path = "examples/demo.rs"
test = true

[[example]]
name = "plain"
path = "examples/plain.rs"

[[bench]]
name = "criterion"
path = "benches/criterion.rs"
harness = false
`))
	if err != nil {
		t.Fatal(err)
	}
	if manifest.version != "0.3.0" {
		t.Errorf("package version = %q, want 0.3.0", manifest.version)
	}
	if len(manifest.targets) != 4 {
		t.Fatalf("targets = %+v, want 4", manifest.targets)
	}
	demo := manifest.targets[1]
	if demo.kind != exampleKind || demo.name != "demo_example" || demo.logical != "demo" || !demo.exampleTest {
		t.Errorf("demo example = %+v", demo)
	}
	plain := manifest.targets[2]
	if plain.kind != exampleKind || plain.name != "plain_example" || plain.exampleTest {
		t.Errorf("plain example = %+v", plain)
	}
	bench := manifest.targets[3]
	if bench.kind != benchKind || bench.name != "criterion_bench" || bench.logical != "criterion" || bench.harness {
		t.Errorf("criterion bench = %+v", bench)
	}
}

func TestParseCargoDashedExample(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n[[example]]\nname = \"my-ex\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	ex := manifest.targets[0]
	if ex.name != "my_ex_example" || ex.crate() != "my_ex" {
		t.Errorf("my-ex example = %+v", ex)
	}
}

func TestParseCargoExampleBenchFailures(t *testing.T) {
	cases := []struct {
		name   string
		source string
		want   string
	}{
		{
			name:   "bench harness enabled",
			source: "[package]\nname = \"demo\"\n[[bench]]\nname = \"b\"\nharness = true\n",
			want:   "harness",
		},
		{
			name:   "bench harness default",
			source: "[package]\nname = \"demo\"\n[[bench]]\nname = \"b\"\n",
			want:   "harness",
		},
		{
			name:   "undeclared required feature",
			source: "[package]\nname = \"demo\"\n[features]\nfast = []\n[[example]]\nname = \"e\"\nrequired-features = [\"fsat\"]\n",
			want:   `requires the feature "fsat"`,
		},
		{
			name:   "required feature of an undeclared dependency",
			source: "[package]\nname = \"demo\"\n[[example]]\nname = \"e\"\nrequired-features = [\"serde/derive\"]\n",
			want:   `requires the feature "serde/derive"`,
		},
		{
			name:   "required optional dependency without its implicit feature",
			source: "[package]\nname = \"demo\"\n[dependencies]\nureq = { version = \"3\", optional = true }\n[features]\nhttp = [\"dep:ureq\"]\n[[example]]\nname = \"e\"\nrequired-features = [\"ureq\"]\n",
			want:   `requires the feature "ureq"`,
		},
		{
			name:   "example harness rejected",
			source: "[package]\nname = \"demo\"\n[[example]]\nname = \"e\"\nharness = false\n",
			want:   "harness",
		},
	}
	for _, tc := range cases {
		if _, err := cargoTargetsOf(tc.source); err == nil || !strings.Contains(err.Error(), tc.want) {
			t.Errorf("%s: err = %v, want %q", tc.name, err, tc.want)
		}
	}
}

func TestCargoDefaultFeatures(t *testing.T) {
	const dependencies = "[package]\nname = \"demo\"\n[dependencies]\nureq = { version = \"3\", optional = true }\njson = { version = \"1\", optional = true }\n"
	for _, tc := range []struct {
		name, features string
		want           []string
		missing        []string
	}{
		{"no features", "", nil, []string{"ureq"}},
		{"no default", "[features]\nhttp = []\n", nil, []string{"ureq"}},
		{"features of features", "[features]\ndefault = [\"net\"]\nnet = [\"http\"]\nhttp = [\"net\", \"ureq\"]\nother = []\n", []string{"default", "http", "net", "ureq"}, nil},
		{"a dependency without its feature", "[features]\ndefault = [\"dep:json\"]\n", []string{"default"}, []string{"ureq"}},
		{"a feature of a dependency", "[features]\ndefault = [\"ureq/tls\", \"json?/std\"]\n", []string{"default", "ureq"}, nil},
	} {
		manifest, err := cargoTargetsOf(dependencies + tc.features + "[[example]]\nname = \"e\"\nrequired-features = [\"ureq\"]\n")
		if err != nil {
			t.Errorf("%s: %v", tc.name, err)
			continue
		}
		if got := manifest.defaults().features; !slices.Equal(got, tc.want) {
			t.Errorf("%s: default features = %q, want %q", tc.name, got, tc.want)
		}
		if got := manifest.targets[0].missingFeatures; !slices.Equal(got, tc.missing) {
			t.Errorf("%s: missing features = %q, want %q", tc.name, got, tc.missing)
		}
	}
}

func TestParseCargoRequiredFeatures(t *testing.T) {
	const manifest = `[package]
name = "demo"
[dependencies]
ureq = { version = "3", optional = true }
my-json = "1"
[target.'cfg(unix)'.dependencies]
nix = { version = "0.30", optional = true }
[features]
http = []
[lib]
required-features = ["unknown"]
`
	for _, feature := range []string{"http", "ureq", "nix", "my-json/std"} {
		source := manifest + "[[example]]\nname = \"e\"\nrequired-features = [\"" + feature + "\"]\n"
		if _, err := cargoTargetsOf(source); err != nil {
			t.Errorf("feature %s: %v", feature, err)
		}
	}
}

func TestParseCargoLibraryOfSeveralCrateTypes(t *testing.T) {
	for _, tc := range []struct {
		crateTypes string
		other      []string
	}{
		{`["cdylib", "rlib"]`, []string{"cdylib"}},
		{`["lib", "staticlib", "cdylib"]`, []string{"staticlib", "cdylib"}},
		{`["lib", "rlib"]`, nil},
	} {
		manifest, err := cargoTargetsOf("[package]\nname = \"demo\"\n[lib]\ncrate-type = " + tc.crateTypes + "\n")
		if err != nil {
			t.Errorf("%s: %v", tc.crateTypes, err)
			continue
		}
		lib := manifest.targets[0]
		if dxKindFor(lib) != libraryKind || !slices.Equal(lib.otherCrateTypes, tc.other) {
			t.Errorf("%s: kind %s, other crate types %q, want %s and %q", tc.crateTypes, dxKindFor(lib), lib.otherCrateTypes, libraryKind, tc.other)
		}
	}
}

func TestParseCargoLibFlavors(t *testing.T) {
	cases := []struct {
		source string
		flavor string
	}{
		{"[package]\nname = \"demo\"\n[lib]\nproc-macro = true\n", "proc-macro"},
		{"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"cdylib\"]\n", "cdylib"},
		{"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"staticlib\"]\n", "staticlib"},
		{"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"rlib\"]\n", ""},
		{"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"proc-macro\"]\n", "proc-macro"},
		{"[package]\nname = \"demo\"\n[lib]\ncrate-type = []\n", ""},
		{"[package]\nname = \"demo\"\n[lib]\n", ""},
	}
	for _, tc := range cases {
		manifest, err := parseCargoManifest("Cargo.toml", []byte(tc.source))
		if err != nil {
			t.Errorf("source %q: unexpected error %v", tc.source, err)
			continue
		}
		if manifest.targets[0].flavor != tc.flavor {
			t.Errorf("source %q: flavor = %q, want %q", tc.source, manifest.targets[0].flavor, tc.flavor)
		}
	}
	failures := []string{
		"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"cdylib\", \"staticlib\"]\n",
		"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"dylib\"]\n",
		"[package]\nname = \"demo\"\n[lib]\ncrate-type = [\"rlib\", \"cdylb\"]\n",
		"[package]\nname = \"demo\"\n[lib]\nproc-macro = true\ncrate-type = [\"cdylib\"]\n",
		"[package]\nname = \"demo\"\n[lib]\nproc-macro = true\ncrate-type = [\"staticlib\"]\n",
		"[package]\nname = \"demo\"\n[lib]\nproc-macro = true\ncrate-type = [\"rlib\"]\n",
	}
	for _, source := range failures {
		if _, err := cargoTargetsOf(source); err == nil {
			t.Errorf("expected failure for %q", source)
		}
	}
}

func TestParseCargoBuildScript(t *testing.T) {
	disabled, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\nbuild = false\n"))
	if err != nil {
		t.Fatal(err)
	}
	if disabled.build == nil || !disabled.build.disabled {
		t.Errorf("build = false: %+v, want disabled", disabled.build)
	}
	explicit, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\nbuild = \"tool/gen.rs\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if explicit.build == nil || explicit.build.disabled || explicit.build.path != "tool/gen.rs" {
		t.Errorf("build path: %+v", explicit.build)
	}
	def, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\nbuild = true\n"))
	if err != nil {
		t.Fatal(err)
	}
	if def.build == nil || def.build.path != "build.rs" {
		t.Errorf("build = true: %+v, want build.rs", def.build)
	}
	undeclared, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if withErr := undeclared.withImplicitTargets(map[string]bool{"build.rs": true}, "", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if undeclared.build == nil || undeclared.build.disabled || undeclared.build.path != "build.rs" {
		t.Errorf("undeclared build.rs: %+v, want build.rs", undeclared.build)
	}
	if withErr := disabled.withImplicitTargets(map[string]bool{"build.rs": true}, "", nothingExcluded); withErr != nil {
		t.Fatal(withErr)
	}
	if !disabled.build.disabled {
		t.Errorf("build = false beside build.rs: %+v, want disabled", disabled.build)
	}
	scoped, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n[build-dependencies]\ncc = \"1\"\nlocal = { path = \"../local\", version = \"0.2\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	if !scoped.buildDeps["cc"].external {
		t.Errorf("cc build dep = %+v, want external", scoped.buildDeps["cc"])
	}
	if local := scoped.buildDeps["local"]; local.external || local.version != "0.2" || local.depPath != "../local" {
		t.Errorf("local build dep = %+v", local)
	}
}

func TestVersionReqSatisfied(t *testing.T) {
	cases := []struct {
		version string
		req     string
		want    bool
	}{
		{"1.2.3", "1", true},
		{"1.9.0", "^1.2", true},
		{"2.0.0", "1", false},
		{"0.2.5", "0.2", true},
		{"0.3.0", "0.2", false},
		{"0.5.0", "^0", true},
		{"1.0.0", "^0", false},
		{"0.0.3", "^0.0.3", true},
		{"0.0.4", "^0.0.3", false},
		{"1.2.3", "~1.2.0", true},
		{"1.3.0", "~1.2.0", false},
		{"1.9.0", "~1", true},
		{"2.0.0", "~1", false},
		{"1.2.3", "=1.2.3", true},
		{"1.2.4", "=1.2.3", false},
		{"1.2.3", ">=1.0, <2.0", true},
		{"2.0.0", ">=1.0, <2.0", false},
		{"1.2.3", "<=1.2.3", true},
		{"1.2.4", "<=1.2.3", false},
		{"1.2.4", ">1.2.3", true},
		{"1.2.3", ">1.2.3", false},
		{"1.2.3-rc.1", "^1.0", true},
		{"1.2.3+build", "=1.2.3", true},
		{"1.2.3.4", "=1.2.3", true},
		{"abc", ">=1.0", false},
		{"0.2.5", "=0.2", true},
		{"0.3.0", "=0.2", false},
		{"1.2.0", "=1", true},
		{"2.0.0", "=1", false},
		{"0.2.9", "0.2.*", true},
		{"0.3.0", "0.2.*", false},
		{"1.9.0", "1.*", true},
		{"1.9.0", "^1.*", true},
		{"2.0.0", "1.*", false},
		{"1.2.3", "1.x", true},
		{"0.0.5", "^0.0", true},
		{"0.1.0", "^0.0", false},
		{"1.5.0", "<=1", true},
		{"2.0.0", "<=1", false},
		{"1.2.9", "<=1.2", true},
		{"1.9.0", ">1", false},
		{"2.0.0", ">1", true},
		{"1.3.0", ">1.2", true},
		{"1.2.3", ">=1.0, <=1", true},
		{"1.2.3", "~1.*", true},
		{"1.2.3", ">=foo", true},
		{"1.2.3", "*", true},
		{"1.2.3", "", true},
	}
	for _, tc := range cases {
		if got := versionReqSatisfied(tc.version, tc.req); got != tc.want {
			t.Errorf("versionReqSatisfied(%q, %q) = %v, want %v", tc.version, tc.req, got, tc.want)
		}
	}
}

func TestCheckPathDepVersions(t *testing.T) {
	root := t.TempDir()
	fixture.Write(t, root, "helper/Cargo.toml", "[package]\nname = \"helper\"\nversion = \"0.2.0\"\n")
	fixture.Write(t, root, "noversion/Cargo.toml", "[package]\nname = \"noversion\"\n")
	fixture.Write(t, root, "broken/Cargo.toml", "[package]\nname = nope\n")
	fixture.Write(t, root, "ws/Cargo.toml", "[workspace]\n[workspace.package]\nversion = \"0.2.0\"\n")
	fixture.Write(t, root, "ws/dotted/Cargo.toml", "[package]\nname = \"dotted\"\nversion.workspace = true\n")
	fixture.Write(t, root, "ws/inline/Cargo.toml", "[package]\nname = \"inline\"\nversion = { workspace = true }\n")
	fixture.Write(t, root, "bare/Cargo.toml", "[workspace]\n")
	fixture.Write(t, root, "bare/member/Cargo.toml", "[package]\nname = \"member\"\nversion.workspace = true\n")
	fixture.Write(t, root, "orphan/Cargo.toml", "[package]\nname = \"orphan\"\nversion.workspace = true\n")
	fixture.Write(t, root, "badroot/Cargo.toml", "[package]\nname = \"badroot\"\nversion.workspace = true\nworkspace = \"../helper\"\n")
	fixture.Write(t, root, "app/Cargo.toml", "[package]\nname = \"app\"\n")
	check := func(depPath, version string) error {
		m := &cargoManifest{
			normalDeps: map[string]cargoDependency{
				"helper": {version: version, depPath: depPath},
				"free":   {depPath: "../helper"},
				"ext":    {external: true, version: "1", depPath: "../helper"},
			},
			devDeps:   map[string]cargoDependency{},
			buildDeps: map[string]cargoDependency{},
		}
		l := &rustLang{}
		return l.checkPathDepVersions(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "app"), Rel: "app"}, "app/Cargo.toml", m)
	}
	cases := []struct {
		depPath, version, want string
	}{
		{"../helper", "^0.2", ""},
		{"../helper", "=0.2", ""},
		{"../ws/dotted", "^0.2", ""},
		{"../ws/inline", "^0.2", ""},
		{"../helper", "^0.3", `rust: path dependency "helper" provides version 0.2.0 at helper/Cargo.toml, which does not satisfy "^0.3" required by app/Cargo.toml`},
		{"../ws/dotted", "^0.3", "does not satisfy"},
		{"../noversion", "1", `rust: path dependency "helper" at noversion/Cargo.toml declares no [package] version while app/Cargo.toml requires "1"`},
		{"../bare/member", "1", "bare/member/Cargo.toml declares no [package] version"},
		{"../orphan", "1", "orphan/Cargo.toml declares no [package] version"},
		{"../badroot", "1", "rust: badroot/Cargo.toml: package.workspace points at helper/Cargo.toml which declares no [workspace]"},
		{"../missing", "1", `rust: path dependency "helper" points at missing/Cargo.toml without a readable Cargo.toml; fix the path`},
		{"../broken", "1", "rust: broken/Cargo.toml:2: "},
		{"../../outside", "1", ""},
		{"..", "1", "points at Cargo.toml without a readable Cargo.toml"},
	}
	for _, tc := range cases {
		err := check(tc.depPath, tc.version)
		if tc.want == "" && err != nil {
			t.Errorf("%s %s rejected: %v", tc.depPath, tc.version, err)
		}
		if tc.want != "" && (err == nil || !strings.Contains(err.Error(), tc.want)) {
			t.Errorf("%s %s err = %v, want %q", tc.depPath, tc.version, err, tc.want)
		}
	}
}

func TestParseCargoWorkspacePackage(t *testing.T) {
	cases := []struct {
		manifest                       string
		inheritVersion, inheritEdition bool
		version, edition, path         string
	}{
		{"[package]\nname = \"a\"\nversion.workspace = true\nedition.workspace = true\n", true, true, "", "2015", ""},
		{"[package]\nname = \"a\"\nversion = { workspace = true }\nedition = {workspace=true}\n", true, true, "", "2015", ""},
		{"[package]\nname = \"a\"\nversion = \"1.2.3\"\nedition = \"2018\"\nworkspace = \"../root/\"\n", false, false, "1.2.3", "2018", "../root"},
		{"[package]\nname = \"a\"\n\"version\".workspace = true\n", true, false, "", "2015", ""},
	}
	for _, tc := range cases {
		m, err := parseCargoManifest("Cargo.toml", []byte(tc.manifest))
		if err != nil {
			t.Errorf("parse %q: %v", tc.manifest, err)
			continue
		}
		if m.inheritVersion != tc.inheritVersion || m.inheritEdition != tc.inheritEdition || m.version != tc.version || m.edition != tc.edition || m.workspacePath != tc.path {
			t.Errorf("parse %q = %+v", tc.manifest, m)
		}
	}
	root, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\n[workspace.package]\nversion = \"0.3.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n"))
	if err != nil || root.workspaceVersion != "0.3.0" || root.workspaceEdition != "2024" || !root.workspaceRoot || !root.virtual {
		t.Errorf("workspace.package root = %+v, %v", root, err)
	}
	pkg := "[package]\nname = \"a\"\n"
	failures := []struct{ manifest, want string }{
		{pkg + "version.workspace = \"yes\"\n", "Cargo.toml: package.version must be a string or { workspace = true }"},
		{pkg + "edition.workspace = false\n", "Cargo.toml: package.edition must be a string or { workspace = true }"},
		{pkg + "version = { workspace = false }\n", "Cargo.toml: package.version must be a string or { workspace = true }"},
		{pkg + "edition = { workspace = true, x = 1 }\n", "Cargo.toml: package.edition must be a string or { workspace = true }"},
		{pkg + "version = { workspace }\n", "Cargo.toml:3:"},
		{pkg + "version = 1\n", "Cargo.toml: package.version must be a string or { workspace = true }"},
		{pkg + "workspace = 1\n", "Cargo.toml:3: package.workspace: must be a string"},
		{"[workspace]\n[workspace.package]\nversion = 1\n", "Cargo.toml:3: workspace.package.version: must be a string"},
	}
	for _, tc := range failures {
		if _, parseErr := parseCargoManifest("Cargo.toml", []byte(tc.manifest)); parseErr == nil || !strings.Contains(parseErr.Error(), tc.want) {
			t.Errorf("parse %q err = %v, want %q", tc.manifest, parseErr, tc.want)
		}
	}
}

func TestParseCargoExamplePathDerived(t *testing.T) {
	manifest, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n[[example]]\npath = \"examples/foo.rs\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if len(manifest.targets) != 1 {
		t.Fatalf("targets = %+v", manifest.targets)
	}
	example := manifest.targets[0]
	if example.kind != exampleKind || example.name != "foo_example" || example.logical != "foo" || example.path != "examples/foo.rs" {
		t.Errorf("path-derived example = %+v", example)
	}
	if _, parseErr := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n[dependencies]\nfoo = { version = \"1\", path\n")); parseErr == nil || !strings.Contains(parseErr.Error(), "Cargo.toml:4:") {
		t.Errorf("truncated inline dep err = %v", parseErr)
	}
}

func TestParseCargoVirtualWorkspace(t *testing.T) {
	virtual, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\nmembers = [\"crates/api\"]\nresolver = \"2\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if !virtual.virtual || len(virtual.targets) != 0 {
		t.Errorf("virtual manifest = %+v, want virtual with no targets", virtual)
	}
	dotted, err := parseCargoManifest("Cargo.toml", []byte("[workspace.dependencies]\nserde = \"1\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if !dotted.virtual {
		t.Errorf("dotted workspace manifest = %+v, want virtual", dotted)
	}
	packaged, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\n\n[package]\nname = \"demo\"\n"))
	if err != nil {
		t.Fatal(err)
	}
	if packaged.virtual || packaged.packageName != "demo" {
		t.Errorf("root package manifest = %+v, want non-virtual demo", packaged)
	}
	if _, parseErr := parseCargoManifest("Cargo.toml", []byte("readme = true\n")); parseErr == nil {
		t.Error("bare manifest without [package] or [workspace] accepted")
	}
}

func TestCargoDependencyForms(t *testing.T) {
	const pkg = "[package]\nname = \"demo\"\n"
	type want struct {
		table     string
		key       string
		label     string
		external  bool
		depPath   string
		version   string
		workspace bool
	}
	cases := []struct {
		name     string
		manifest string
		want     []want
	}{
		{"dotted workspace", pkg + "[dependencies]\nserde.workspace = true\n", []want{{"normal", "serde", "serde", true, "", "", true}}},
		{"inline workspace", pkg + "[dependencies]\nserde = { workspace = true, features = [\"derive\"] }\n", []want{{"normal", "serde", "serde", true, "", "", true}}},
		{"table version", pkg + "[dependencies.serde]\nversion = \"1\"\nfeatures = [\"derive\"]\n", []want{{"normal", "serde", "serde", true, "", "1", false}}},
		{"table path", pkg + "[dev-dependencies.helper-lib]\npath = \"../helper\"\nversion = \"0.2\"\n", []want{{"dev", "helper_lib", "helper-lib", false, "../helper", "0.2", false}}},
		{"target cfg", pkg + "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n", []want{{"normal", "libc", "libc", true, "", "0.2", false}}},
		{"target triple dev", pkg + "[target.\"x86_64-pc-windows-msvc\".dev-dependencies]\nwinapi = \"0.3\"\n", []want{{"dev", "winapi", "winapi", true, "", "0.3", false}}},
		{"target cfg table", pkg + "[target.'cfg(any(unix, target_os = \"wasi\"))'.build-dependencies.nix]\nversion = \"0.27\"\n", []want{{"build", "nix", "nix", true, "", "0.27", false}}},
		{"xpath feature", pkg + "[dependencies]\nfoo = { version = \"1\", features = [\"xpath\"] }\n", []want{{"normal", "foo", "foo", true, "", "1", false}}},
		{"package rename", pkg + "[dependencies]\nfoo = { package = \"pathdiff\", version = \"0.2\" }\n", []want{{"normal", "foo", "pathdiff", true, "", "0.2", false}}},
		{"local path", pkg + "[dependencies]\nx = { path = \"../x\" }\n", []want{{"normal", "x", "x", false, "../x", "", false}}},
		{"workspace deps", "[workspace]\nmembers = [\"a\"]\n[workspace.dependencies]\nserde = \"1\"\napi = { path = \"crates/api\", version = \"0.1\" }\n[workspace.dependencies.json]\npackage = \"serde_json\"\n", []want{
			{"workspace", "serde", "serde", true, "", "1", false},
			{"workspace", "api", "api", false, "crates/api", "0.1", false},
			{"workspace", "json", "serde_json", true, "", "", false},
		}},
		{"quoted key", pkg + "[dependencies]\n\"serde-json\" = \"1\"\n'tokio'.version = \"1\"\n", []want{
			{"normal", "serde_json", "serde-json", true, "", "1", false},
			{"normal", "tokio", "tokio", true, "", "1", false},
		}},
		{"unconditional wins", pkg + "[target.'cfg(unix)'.dependencies]\nlibc = { path = \"../libc\" }\n[dependencies]\nlibc = \"0.2\"\n[target.'cfg(windows)'.dependencies]\nlibc = { path = \"../win\" }\n", []want{{"normal", "libc", "libc", true, "", "0.2", false}}},
		{"workspace false", pkg + "[dependencies]\nfoo = { version = \"1\", workspace = false, package = \"bar\" }\n", []want{{"normal", "foo", "bar", true, "", "1", false}}},
		{"comment quote", pkg + "description = \"say \\\"hi\\\" # [\"\n[dependencies]\nfoo = \"1\" # it's fine\n[target.'cfg(feature = \"a#b\")'.dependencies]\nbar = \"2\"\n", []want{
			{"normal", "foo", "foo", true, "", "1", false},
			{"normal", "bar", "bar", true, "", "2", false},
		}},
		{"literal version", pkg + "[dependencies]\nfoo = '1.0'\n", []want{{"normal", "foo", "foo", true, "", "1.0", false}}},
		{"literal inline path", pkg + "[dependencies]\nfoo = { path = '../x' }\n", []want{{"normal", "foo", "foo", false, "../x", "", false}}},
		{"literal table", pkg + "[dependencies.foo]\npackage = 'bar'\nversion = '1'\n", []want{{"normal", "foo", "bar", true, "", "1", false}}},
		{"literal target", pkg + "[target.'cfg(unix)'.dependencies]\nlibc = '0.2'\n", []want{{"normal", "libc", "libc", true, "", "0.2", false}}},
		{"agreeing cfgs", pkg + "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n[target.'cfg(windows)'.dependencies]\nlibc = { version = \"0.2.1\", features = [\"std\"] }\n", []want{{"normal", "libc", "libc", true, "", "0.2", false}}},
		{"other headers", pkg + "[dependencies.serde.extra]\nx = 1\n[workspace.dependencies.a.b]\ny = 2\n[target.unix]\nz = 3\n[target.'cfg(unix)'.other]\nw = 4\n", []want{
			{"normal", "serde", "serde", true, "", "", false},
			{"workspace", "a", "a", true, "", "", false},
		}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			manifest, err := parseCargoManifest("Cargo.toml", []byte(tc.manifest))
			if err != nil {
				t.Fatal(err)
			}
			tables := map[string]map[string]cargoDependency{"normal": manifest.normalDeps, "dev": manifest.devDeps, "build": manifest.buildDeps, "workspace": manifest.workspaceDeps}
			count := 0
			for _, deps := range tables {
				count += len(deps)
			}
			if count != len(tc.want) {
				t.Errorf("deps = %+v, want %d entries", tables, len(tc.want))
			}
			for _, w := range tc.want {
				got, ok := tables[w.table][w.key]
				expected := cargoDependency{external: w.external, label: w.label, version: w.version, depPath: w.depPath, workspace: w.workspace}
				got.renamed = false
				got.targeted = false
				if !ok || got != expected {
					t.Errorf("%s[%s] = %+v (present %v), want %+v", w.table, w.key, got, ok, expected)
				}
			}
		})
	}
	failures := []struct {
		manifest string
		want     string
	}{
		{pkg + "[target.'cfg(unix).dependencies]\n", "Cargo.toml:3:"},
		{pkg + "[dependencies]\n'foo.version = \"1\"\n", "Cargo.toml:4:"},
		{pkg + "[dependencies]\nfoo = 1\n", "Cargo.toml: dependencies.foo must be a version string or a table"},
		{pkg + "[dependencies]\nfoo = { version = }\n", "Cargo.toml:4:"},
		{pkg + "[dependencies]\nfoo = { version = 1 }\n", "Cargo.toml: dependencies.foo.version must be a string"},
		{pkg + "[dependencies]\nfoo = { path = 1 }\n", "Cargo.toml: dependencies.foo.path must be a string"},
		{pkg + "[dependencies.foo]\npackage = true\n", "Cargo.toml: dependencies.foo.package must be a string"},
		{pkg + "[dependencies]\nfoo = 'a'b'\n", "Cargo.toml:4:"},
		{pkg + "[target.'cfg(unix)'.dependencies]\nfoo = { path = \"../u\" }\n[target.'cfg(windows)'.dependencies]\nfoo = { version = \"1\", package = \"foo-win\" }\n", "Cargo.toml: target.'cfg(windows)'.dependencies.foo differs from target.'cfg(unix)'.dependencies.foo"},
		{pkg + "[dependencies]\nfoo.workspace = \"yes\"\n", "Cargo.toml: dependencies.foo.workspace must be true or false"},
		{pkg + "[dependencies]\nfoo.workspace = true\nfoo.package = \"bar\"\n", "Cargo.toml: dependencies.foo sets both workspace = true and package"},
	}
	for _, tc := range failures {
		if _, err := parseCargoManifest("Cargo.toml", []byte(tc.manifest)); err == nil || !strings.Contains(err.Error(), tc.want) {
			t.Errorf("parse %q err = %v, want %q", tc.manifest, err, tc.want)
		}
	}
	root, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\n"))
	if err != nil || !root.workspaceRoot {
		t.Errorf("workspace root = %+v, %v", root, err)
	}
	member, err := parseCargoManifest("Cargo.toml", []byte(pkg))
	if err != nil || member.workspaceRoot {
		t.Errorf("member = %+v, %v", member, err)
	}
}

func TestCargoInheritWorkspaceDeps(t *testing.T) {
	root, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\n[workspace.dependencies]\nserde = \"1\"\njson = { package = \"serde_json\", version = \"1.0\" }\napi = { path = \"crates/api\", version = \"0.1.0\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	member, err := parseCargoManifest("crates/app/Cargo.toml", []byte("[package]\nname = \"app\"\n[dependencies]\nserde.workspace = true\njson = { workspace = true, features = [\"std\"] }\nlocal = { path = \"../local\" }\n[dev-dependencies]\napi.workspace = true\n"))
	if err != nil {
		t.Fatal(err)
	}
	if inheritErr := member.inheritWorkspaceDeps("crates/app", "", root); inheritErr != nil {
		t.Fatal(inheritErr)
	}
	wants := map[string]cargoDependency{
		"serde": {external: true, label: "serde", version: "1", workspace: true},
		"json":  {external: true, label: "serde_json", version: "1.0", workspace: true, renamed: true},
		"local": {label: "local", depPath: "../local"},
	}
	for key, want := range wants {
		if got := member.normalDeps[key]; got != want {
			t.Errorf("normal %s = %+v, want %+v", key, got, want)
		}
	}
	if got, want := member.devDeps["api"], (cargoDependency{label: "api", version: "0.1.0", depPath: "../api", workspace: true}); got != want {
		t.Errorf("dev api = %+v, want %+v", got, want)
	}
	nested, err := parseCargoManifest("tools/x/Cargo.toml", []byte("[package]\nname = \"x\"\n[build-dependencies]\napi.workspace = true\n"))
	if err != nil {
		t.Fatal(err)
	}
	if inheritErr := nested.inheritWorkspaceDeps("tools/x", "", root); inheritErr != nil || nested.buildDeps["api"].depPath != "../../crates/api" {
		t.Errorf("nested api = %+v, %v", nested.buildDeps["api"], inheritErr)
	}
	self, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"x\"\n[dependencies]\napi.workspace = true\n"))
	if err != nil {
		t.Fatal(err)
	}
	if inheritErr := self.inheritWorkspaceDeps("crates/api", "crates/api", &cargoManifest{workspaceDeps: map[string]cargoDependency{"api": {label: "api"}}}); inheritErr != nil || self.normalDeps["api"].depPath != "." {
		t.Errorf("self api = %+v, %v", self.normalDeps["api"], inheritErr)
	}
	if got := relSlashPath("", "crates/api"); got != "crates/api" {
		t.Errorf("relSlashPath from root = %q", got)
	}
	missing, err := parseCargoManifest("crates/app/Cargo.toml", []byte("[package]\nname = \"app\"\n[dependencies]\nrand-core.workspace = true\n"))
	if err != nil {
		t.Fatal(err)
	}
	if subject, ok := missing.inheritsWorkspace(); !ok || subject != `dependency "rand-core"` {
		t.Errorf("inheritsWorkspace = %q, %v", subject, ok)
	}
	if _, ok := member.inheritsWorkspace(); !ok {
		t.Error("member workspace dep not reported")
	}
	if _, ok := root.inheritsWorkspace(); ok {
		t.Error("root reports a workspace dep")
	}
	for _, tc := range []struct {
		m    cargoManifest
		want string
	}{
		{cargoManifest{inheritVersion: true, inheritEdition: true}, "package.version"},
		{cargoManifest{inheritEdition: true}, "package.edition"},
	} {
		if subject, ok := tc.m.inheritsWorkspace(); !ok || subject != tc.want {
			t.Errorf("inheritsWorkspace = %q, %v, want %q", subject, ok, tc.want)
		}
	}
	pkgRoot := &cargoManifest{workspaceVersion: "0.4.0", workspaceEdition: "2018"}
	inherits := &cargoManifest{edition: "2021", version: "9.9.9", inheritEdition: true}
	if inheritErr := inherits.inheritWorkspacePackage("", pkgRoot); inheritErr != nil || inherits.edition != "2018" || inherits.version != "9.9.9" {
		t.Errorf("inherit edition = %+v, %v", inherits, inheritErr)
	}
	inherits.inheritVersion = true
	if inheritErr := inherits.inheritWorkspacePackage("", pkgRoot); inheritErr != nil || inherits.version != "0.4.0" {
		t.Errorf("inherit version = %+v, %v", inherits, inheritErr)
	}
	if inheritErr := (&cargoManifest{inheritVersion: true}).inheritWorkspacePackage("nested", root); inheritErr == nil || inheritErr.Error() != "package.version sets workspace = true but nested/Cargo.toml has no [workspace.package] version" {
		t.Errorf("missing version err = %v", inheritErr)
	}
	if inheritErr := (&cargoManifest{inheritEdition: true}).inheritWorkspacePackage("", root); inheritErr == nil || inheritErr.Error() != "package.edition sets workspace = true but Cargo.toml has no [workspace.package] edition" {
		t.Errorf("missing edition err = %v", inheritErr)
	}
	if inheritErr := missing.inheritWorkspaceDeps("crates/app", "nested", root); inheritErr == nil || inheritErr.Error() != `dependency "rand-core" sets workspace = true but nested/Cargo.toml has no [workspace.dependencies] entry` {
		t.Errorf("missing entry err = %v", inheritErr)
	}
}

func TestCargoRenamedFlag(t *testing.T) {
	root, err := parseCargoManifest("Cargo.toml", []byte("[workspace]\n[workspace.dependencies]\napiv = { path = \"crates/api\", package = \"api\", version = \"0.1.0\" }\nplain = { path = \"crates/plain\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	member, err := parseCargoManifest("crates/app/Cargo.toml", []byte("[package]\nname = \"app\"\n[dependencies]\napiv.workspace = true\nplain.workspace = true\nother = { path = \"../o\", package = \"o\" }\n"))
	if err != nil {
		t.Fatal(err)
	}
	if inheritErr := member.inheritWorkspaceDeps("crates/app", "", root); inheritErr != nil {
		t.Fatal(inheritErr)
	}
	for key, want := range map[string]bool{"apiv": true, "plain": false, "other": true} {
		if got := member.normalDeps[key].renamed; got != want {
			t.Errorf("%s renamed = %v, want %v", key, got, want)
		}
	}
	if _, parseErr := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"x\"\n[target.'cfg(unix)'.dependencies]\nfoo = { path = \"../a\", package = \"a\" }\n[target.'cfg(windows)'.dependencies]\nfoo = { path = \"../a\" }\n")); parseErr == nil {
		t.Error("expected error for differing renamed flag between cfgs")
	}
}

func TestLibCrateName(t *testing.T) {
	cases := map[string]string{
		"[package]\nname = \"my-pkg\"\n":                             "my_pkg",
		"[package]\nname = \"my-pkg\"\n[lib]\nname = \"core_api\"\n": "core_api",
	}
	for src, want := range cases {
		m, err := parseCargoManifest("Cargo.toml", []byte(src))
		if err != nil {
			t.Fatal(err)
		}
		if got := m.libCrateName(); got != want {
			t.Errorf("libCrateName(%q) = %q, want %q", src, got, want)
		}
	}
	if got := (&cargoManifest{packageName: "bad name"}).libCrateName(); got != "" {
		t.Errorf("bad name libCrateName = %q, want empty", got)
	}
}

func TestParseCargoTOMLForms(t *testing.T) {
	source := `[package]
name = "demo" # comment inside a value line

[[test]]
name = "late"
harness = false

[lib]
crate-type = [
  "rlib", # the default
]
required-features = [
  # none yet
]

[[bin]]
name = "tool"

[dependencies]
foo = {
  version = "1",
  path = '..\x#y',
}
bar = { package = 'b\a#r', version = "2" }
`
	manifest, err := parseCargoManifest("Cargo.toml", []byte(source))
	if err != nil {
		t.Fatal(err)
	}
	var kinds []string
	for _, target := range manifest.targets {
		kinds = append(kinds, target.kind)
	}
	if got := strings.Join(kinds, ","); got != libraryKind+","+binaryKind+","+testKind {
		t.Errorf("target order = %s", got)
	}
	if lib := manifest.targets[0]; lib.flavor != "" || len(lib.crateTypes) != 1 || len(lib.requiredFeatures) != 0 {
		t.Errorf("lib = %+v", lib)
	}
	if foo := manifest.normalDeps["foo"]; foo.external || foo.depPath != `..\x#y` || foo.version != "1" {
		t.Errorf("foo = %+v", foo)
	}
	if bar := manifest.normalDeps["bar"]; bar.label != `b\a#r` || !bar.renamed {
		t.Errorf("bar = %+v", bar)
	}
	empty, err := parseCargoManifest("Cargo.toml", []byte("[package]\nname = \"demo\"\n[lib]\ncrate-type = []\n"))
	if err != nil || empty.targets[0].flavor != "" {
		t.Errorf("empty crate-type = %+v, %v", empty, err)
	}
	virtual, err := parseCargoManifest("Cargo.toml", []byte("[workspace.dependencies]\nserde = \"1\"\n"))
	if err != nil || !virtual.virtual || virtual.workspaceDeps["serde"].version != "1" {
		t.Errorf("workspace.dependencies only = %+v, %v", virtual, err)
	}
	pkg := "[package]\nname = \"demo\"\n"
	failures := []struct{ manifest, want string }{
		{pkg + "name = \"again\"\n", "Cargo.toml:3:"},
		{pkg + "autobins = \"no\"\n", "Cargo.toml:3: package.autobins: must be true or false"},
		{pkg + "[[test]]\nname = \"t\"\nharness = \"yes\"\n", "Cargo.toml:5: test.harness: must be true or false"},
		{pkg + "[lib]\ncrate-type = [1]\n", "Cargo.toml:4: lib.crate-type: must be a list of strings"},
		{pkg + "[[bin]]\nname = 1\n", "Cargo.toml:4: bin.name: must be a string"},
	}
	for _, tc := range failures {
		_, parseErr := parseCargoManifest("Cargo.toml", []byte(tc.manifest))
		if parseErr == nil || !strings.Contains(parseErr.Error(), tc.want) {
			t.Errorf("parse %q err = %v, want %q", tc.manifest, parseErr, tc.want)
		} else if strings.Contains(parseErr.Error(), "cargoTOML") || strings.Contains(parseErr.Error(), "rust.") {
			t.Errorf("parse %q leaks Go types: %v", tc.manifest, parseErr)
		}
	}
}

func TestCargoDepAndroidCfgRecorded(t *testing.T) {
	pkg := "[package]\nname = \"x\"\nversion = \"0.1.0\"\n"
	cases := []struct {
		name, manifest string
		android        bool
		cfgs           int
	}{
		{"android only", pkg + "[target.'cfg(target_os = \"android\")'.dependencies]\nx = { path = \"../x\" }\n", true, 1},
		{"unconditional wins", pkg + "[dependencies]\nx = { path = \"../x\" }\n[target.'cfg(target_os = \"android\")'.dependencies]\nx = { path = \"../x\" }\n", false, 0},
		{"unknown cfg", pkg + "[target.'cfg(unix)'.dependencies]\nx = { path = \"../x\" }\n", false, 1},
		{"android and unknown", pkg + "[target.'cfg(unix)'.dependencies]\nx = { path = \"../x\" }\n[target.'cfg(target_os = \"android\")'.dependencies]\nx = { path = \"../x\" }\n", false, 2},
		{"external android", pkg + "[target.'cfg(target_os=\"android\")'.dependencies]\nx = \"1\"\n", false, 0},
	}
	for _, tc := range cases {
		manifest, err := parseCargoManifest("Cargo.toml", []byte(tc.manifest))
		if err != nil {
			t.Fatalf("%s: %v", tc.name, err)
		}
		dep := manifest.normalDeps["x"]
		androidOnly := dep.platformConstraint() == androidPlatformConstraint
		if androidOnly != tc.android || cfgCount(dep.cfgs) != tc.cfgs {
			t.Errorf("%s: androidOnly=%v cfgs=%q", tc.name, androidOnly, dep.cfgs)
		}
	}
}

func cfgCount(cfgs string) int {
	if cfgs == "" {
		return 0
	}
	return strings.Count(cfgs, "\n") + 1
}

func TestCargoCfgPlatformCompound(t *testing.T) {
	const is = "@rules_dx//platforms:is_"
	cases := []struct {
		cfg, want string
		fail      bool
	}{
		{cfg: `cfg(unix)`, want: "@platforms//os:android,@platforms//os:freebsd,@platforms//os:ios,@platforms//os:linux,@platforms//os:macos,@platforms//os:netbsd,@platforms//os:openbsd"},
		{cfg: `cfg(any(windows, target_os = "linux"))`, want: "@platforms//os:linux,@platforms//os:windows"},
		{cfg: `cfg(target_os = "wasi")`, want: is + "wasip1_wasm32"},
		{cfg: `cfg(all(unix, windows))`, fail: true},
		{cfg: `cfg(any(unix, feature = "x"))`, want: "@platforms//os:android,@platforms//os:freebsd,@platforms//os:ios,@platforms//os:linux,@platforms//os:macos,@platforms//os:netbsd,@platforms//os:openbsd"},
		{cfg: `cfg(not(windows))`, want: "@platforms//os:android,@platforms//os:freebsd,@platforms//os:ios,@platforms//os:linux,@platforms//os:macos,@platforms//os:netbsd,@platforms//os:openbsd," + is + "wasip1_wasm32," + is + "web_wasm32"},
		{cfg: `cfg(all(unix, not(target_os = "linux")))`, want: "@platforms//os:android,@platforms//os:freebsd,@platforms//os:ios,@platforms//os:macos,@platforms//os:netbsd,@platforms//os:openbsd"},
		{cfg: `cfg(not(target_arch = "x86"))`},
		{cfg: `cfg(target_arch = "aarch64")`, want: "@platforms//os:macos," + is + "android_arm64," + is + "ios_arm64," + is + "ios_sim_arm64," + is + "linux_arm64," + is + "windows_arm64"},
		{cfg: `cfg(all(target_os = "linux", target_arch = "x86_64"))`, want: is + "linux_x86_64"},
		{cfg: `x86_64-pc-windows-msvc`, want: is + "windows_x86_64"},
		{cfg: `riscv64-unknown-linux-gnu`, fail: true},
		{cfg: `x86_64-apple-darwin`, fail: true},
		{cfg: `cfg(all(target_os = "macos", target_arch = "x86_64"))`, fail: true},
		{cfg: `cfg(all(windows, target_env = "msvc", target_vendor = "pc"))`, want: "@platforms//os:windows"},
		{cfg: `cfg(target_env = "p1")`, want: is + "wasip1_wasm32"},
		{cfg: `cfg(all(target_vendor = "apple", target_os = "macos"))`, want: "@platforms//os:macos"},
		{cfg: `cfg(all(target_family = "wasm", target_pointer_width = "32"))`, want: is + "wasip1_wasm32," + is + "web_wasm32"},
		{cfg: `cfg(target_endian = "little")`},
		{cfg: `cfg(target_endian = "big")`, fail: true},
		{cfg: `cfg(all())`},
		{cfg: `cfg(any())`, fail: true},
		{cfg: `cfg(not(unix, windows))`, fail: true},
		{cfg: `cfg(feature = "x")`, fail: true},
		{cfg: `cfg(target_os = linux)`, fail: true},
	}
	for _, tc := range cases {
		got, err := cargoCfgPlatform(tc.cfg)
		if got != tc.want || (err != nil) != tc.fail {
			t.Errorf("%s = %q,%v want %q fail=%v", tc.cfg, got, err, tc.want, tc.fail)
		}
	}
	dep := cargoDependency{cfgs: "cfg(windows)\ncfg(target_os=\"linux\")"}
	if got := dep.platformConstraint(); got != "@platforms//os:linux,@platforms//os:windows" {
		t.Errorf("mixed = %q", got)
	}
}
