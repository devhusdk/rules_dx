package rust

import (
	"maps"
	"path/filepath"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestDerivedNameErrors(t *testing.T) {
	if got, err := BuildScriptName("---"); err == nil {
		t.Errorf("BuildScriptName(\"---\") = %q, want error", got)
	}
}

func TestDerivedNames(t *testing.T) {
	if got := IntegrationTestName("login"); got != "login_test" {
		t.Errorf("IntegrationTestName(login) = %q", got)
	}
	if got := IntegrationTestName("login_test"); got != "login_test" {
		t.Errorf("IntegrationTestName(login_test) = %q", got)
	}
	if got, err := BuildScriptName("my-pkg"); err != nil || got != "my_pkg_build_script" {
		t.Errorf("BuildScriptName = %q, %v", got, err)
	}
}

func TestCrateName(t *testing.T) {
	for in, want := range map[string]string{"my-pkg": "my_pkg", "a--b": "a__b", "_x": "_x", "demo": "demo"} {
		if got, err := CrateName(in); err != nil || got != want {
			t.Errorf("CrateName(%q) = %q, %v, want %q", in, got, err, want)
		}
	}
	for _, in := range []string{"", "a.b", "café"} {
		if got, err := CrateName(in); err == nil {
			t.Errorf("CrateName(%q) = %q, want error", in, got)
		}
	}
}

func TestSiblingLabelRejectsOtherTargets(t *testing.T) {
	c := &config.Config{RepoName: "workspace"}
	for _, value := range []string{
		"",
		":demo_support",
		"//crates/demo:demo_support",
		"//crates/other:demo",
		"//demo",
		"@elsewhere//crates/demo",
		"//crates/demo:",
	} {
		if isSiblingLabel(c, "crates/demo", value, "demo") {
			t.Errorf("isSiblingLabel(%q) = true, want false", value)
		}
	}
}

func TestClashingTestNames(t *testing.T) {
	const (
		tested       = "#[test]\nfn works() {}\n"
		lib          = "crates/demo/src/lib.rs"
		integration  = "crates/demo/tests/demo.rs"
		mappedKind   = "company_test"
		existingUnit = `rust_test(
    name = "demo_test",
    crate = ":demo",
)
`
	)
	type testCase struct {
		name  string
		files map[string]string
		build string
		want  map[string]string
	}
	cases := []testCase{
		{
			name:  "new package",
			files: map[string]string{lib: tested, integration: tested},
			want:  map[string]string{"demo_test": "tests/demo.rs", "demo_unit_test": ":demo"},
		},
		{
			name:  "existing integration test",
			files: map[string]string{lib: tested, integration: tested},
			build: `rust_test(
    name = "demo_test",
    srcs = ["tests/demo.rs"],
    crate_root = "tests/demo.rs",
)
`,
			want: map[string]string{"demo_test": "tests/demo.rs", "demo_unit_test": ":demo"},
		},
		{
			name:  "existing unit test",
			files: map[string]string{lib: tested, integration: tested},
			build: existingUnit,
			want:  map[string]string{"demo_test": ":demo", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name: "existing self-contained unit test",
			files: map[string]string{
				lib:                         "#[cfg(test)]\nmod checks;\n",
				"crates/demo/src/checks.rs": tested,
				integration:                 tested,
			},
			build: `rust_test(
    name = "demo_test",
    srcs = ["src/checks.rs", "src/lib.rs"],
    crate_root = "src/lib.rs",
)
`,
			want: map[string]string{"demo_test": "src/lib.rs", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "existing unit test of a renamed library",
			files: map[string]string{lib: tested, integration: tested},
			build: `rust_library(
    name = "core",
    srcs = ["src/lib.rs"],
    crate_root = "src/lib.rs",
)

rust_test(
    name = "demo_test",
    crate = ":core",
)
`,
			want: map[string]string{"demo_test": ":core", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "existing unit test beside a second handwritten one",
			files: map[string]string{lib: tested, integration: tested},
			build: `rust_test(
    name = "demo_slow_test",
    crate = ":demo",
    args = ["--ignored"],
)

` + existingUnit,
			want: map[string]string{"demo_slow_test": ":demo", "demo_test": ":demo", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "existing unit test of a mapped kind",
			files: map[string]string{lib: tested, integration: tested},
			build: `company_test(
    name = "demo_test",
    crate = ":demo",
)
`,
			want: map[string]string{"demo_test": ":demo", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "second name taken by another integration test",
			files: map[string]string{lib: tested, integration: tested, "crates/demo/tests/demo_unit.rs": tested},
			want: map[string]string{
				"demo_test":           "tests/demo.rs",
				"demo_unit_test":      "tests/demo_unit.rs",
				"demo_unit_unit_test": ":demo",
			},
		},
		{
			name:  "second name taken by a handwritten test",
			files: map[string]string{lib: tested, integration: tested},
			build: `rust_test(
    name = "demo_unit_test",
    crate = "//crates/other",
)
`,
			want: map[string]string{
				"demo_test":           "tests/demo.rs",
				"demo_unit_test":      "//crates/other",
				"demo_unit_unit_test": ":demo",
			},
		},
		{
			name: "library and binary",
			files: map[string]string{
				lib:                             tested,
				"crates/demo/src/main.rs":       "fn main() {}\n" + tested,
				"crates/demo/tests/demo_bin.rs": tested,
			},
			want: map[string]string{
				"demo_test":          ":demo",
				"demo_bin_test":      "tests/demo_bin.rs",
				"demo_bin_unit_test": ":demo_bin",
			},
		},
		{
			name: "cargo package",
			files: map[string]string{
				"crates/demo/Cargo.toml": "[package]\nname = \"demo\"\nedition = \"2021\"\n",
				lib:                      tested,
				integration:              tested,
			},
			want: map[string]string{"demo_test": "tests/demo.rs", "demo_unit_test": ":demo"},
		},
		{
			name: "cargo package with a named test",
			files: map[string]string{
				"crates/demo/Cargo.toml":     "[package]\nname = \"demo\"\nedition = \"2021\"\n[[test]]\nname = \"demo_test\"\npath = \"tests/smoke.rs\"\n",
				lib:                          tested,
				"crates/demo/tests/smoke.rs": tested,
			},
			want: map[string]string{"demo_test": "tests/smoke.rs", "demo_unit_test": ":demo"},
		},
	}
	for _, crate := range []string{
		":demo",
		"demo",
		"//crates/demo",
		"//crates/demo:demo",
		"@//crates/demo",
		"@@//crates/demo:demo",
		"@workspace//crates/demo",
	} {
		cases = append(cases, testCase{
			name:  "existing unit test of crate " + crate,
			files: map[string]string{lib: tested, integration: tested},
			build: "rust_test(\n    name = \"demo_test\",\n    args = [\"--ignored\"],\n    crate = \"" + crate + "\",\n)\n",
			want:  map[string]string{"demo_test": ":demo", "demo_integration_test": "tests/demo.rs"},
		}, testCase{
			name:  "existing unit test with another name of crate " + crate,
			files: map[string]string{lib: tested, integration: tested},
			build: "rust_test(\n    name = \"demo_checks\",\n    args = [\"--ignored\"],\n    crate = \"" + crate + "\",\n)\n",
			want:  map[string]string{"demo_checks": ":demo", "demo_test": "tests/demo.rs"},
		}, testCase{
			name: "existing unit test with another name of self-contained crate " + crate,
			files: map[string]string{
				lib:                         "#[cfg(test)]\nmod checks;\n",
				"crates/demo/src/checks.rs": tested,
				integration:                 tested,
			},
			build: "rust_test(\n    name = \"demo_checks\",\n    args = [\"--ignored\"],\n    crate = \"" + crate + "\",\n)\n",
			want:  map[string]string{"demo_checks": "src/lib.rs", "demo_test": "tests/demo.rs"},
		})
	}
	for _, crate := range []string{"//crates/other", "//crates/demo:", "@alias//crates/demo"} {
		cases = append(cases, testCase{
			name:  "existing test of unrecognized crate " + crate,
			files: map[string]string{lib: tested, integration: tested},
			build: "rust_test(\n    name = \"demo_test\",\n    crate = \"" + crate + "\",\n)\n",
			want:  map[string]string{"demo_test": crate, "demo_unit_test": ":demo", "demo_integration_test": "tests/demo.rs"},
		})
	}
	for _, pair := range []struct {
		checks, slow string
		want         map[string]string
	}{
		{`":demo"`, `":demo"`, map[string]string{"demo_checks": ":demo", "demo_slow": ":demo"}},
		{`":demo"`, `"//crates/demo"`, map[string]string{"demo_checks": ":demo", "demo_slow": "//crates/demo"}},
		{`"//crates/demo"`, `":demo"`, map[string]string{"demo_checks": ":demo", "demo_slow": ":demo"}},
		{`"//crates/demo:demo"`, `"@//crates/demo"`, map[string]string{"demo_checks": ":demo", "demo_slow": "@//crates/demo"}},
		{`"demo"`, `"demo"`, map[string]string{"demo_checks": ":demo", "demo_slow": "demo"}},
		{`select({"//conditions:default": ":demo"})`, `":demo"`, map[string]string{"demo_checks": "", "demo_slow": ":demo"}},
		{`select({"//conditions:default": ":demo"})`, `select({"//conditions:default": "//crates/demo"})`, map[string]string{"demo_checks": "", "demo_slow": "", "demo_test": ":demo"}},
		{`"//crates/other:demo"`, `"//crates/demo"`, map[string]string{"demo_checks": "//crates/other:demo", "demo_slow": ":demo"}},
		{`"@other//crates/demo"`, `":demo"`, map[string]string{"demo_checks": "@other//crates/demo", "demo_slow": ":demo"}},
		{`"//crates/other:demo"`, `"@other//crates/demo"`, map[string]string{"demo_checks": "//crates/other:demo", "demo_slow": "@other//crates/demo", "demo_test": ":demo"}},
	} {
		cases = append(cases, testCase{
			name:  "two handwritten tests of crates " + pair.checks + " and " + pair.slow,
			files: map[string]string{lib: tested},
			build: "rust_test(\n    name = \"demo_checks\",\n    crate = " + pair.checks + ",\n)\n\nrust_test(\n    name = \"demo_slow\",\n    crate = " + pair.slow + ",\n)\n",
			want:  pair.want,
		})
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			fixture.WriteAll(t, root, tc.files)
			var regular []string
			if _, ok := tc.files["crates/demo/Cargo.toml"]; ok {
				regular = []string{"Cargo.toml"}
			}
			c := &config.Config{RepoRoot: root, RepoName: "workspace"}
			build := []byte(tc.build)
			parsed, err := rule.LoadData("BUILD.bazel", "crates/demo", build)
			if err != nil {
				t.Fatal(err)
			}
			kinds := maps.Clone(rustKinds)
			for _, r := range parsed.Rules {
				if r.Kind() == mappedKind {
					c.KindMap = map[string]config.MappedKind{testKind: {FromKind: testKind, KindName: mappedKind}}
					kinds[mappedKind] = rustKinds[testKind]
				}
			}
			run := func(build []byte) ([]byte, map[string]string) {
				file, err := rule.LoadData("BUILD.bazel", "crates/demo", build)
				if err != nil {
					t.Fatal(err)
				}
				l := &rustLang{}
				result := l.GenerateRules(withSubdirs(language.GenerateArgs{
					Config:       c,
					Dir:          filepath.Join(root, "crates", "demo"),
					Rel:          "crates/demo",
					File:         file,
					RegularFiles: regular,
				}))
				if len(l.errors) != 0 {
					t.Fatalf("errors = %v", l.errors)
				}
				for _, r := range result.Gen {
					if mapped, ok := c.KindMap[r.Kind()]; ok {
						r.SetKind(mapped.KindName)
					}
				}
				merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, kinds, nil)
				tests := make(map[string]string)
				for _, r := range file.Rules {
					if r.Kind() == testKind || r.Kind() == mappedKind {
						tests[r.Name()] = r.AttrString("crate") + r.AttrString("crate_root")
					}
				}
				return file.Format(), tests
			}
			first, got := run(build)
			if !maps.Equal(got, tc.want) {
				t.Errorf("tests = %v, want %v", got, tc.want)
			}
			if second, _ := run(first); string(second) != string(first) {
				t.Errorf("second run changed the BUILD file from\n%s\nto\n%s", first, second)
			}
		})
	}
}
