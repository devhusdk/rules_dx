package rust

import (
	"fmt"
	"maps"
	"math/rand/v2"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	bzl "github.com/bazelbuild/buildtools/build"

	"github.com/devhusdk/rules_dx/gazelle/common"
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
		if common.IsSiblingLabel(c, "crates/demo", value, "demo") {
			t.Errorf("IsSiblingLabel(%q) = true, want false", value)
		}
	}
}

func TestClashingTestNames(t *testing.T) {
	const (
		tested       = "#[test]\nfn works() {}\n"
		lib          = "crates/demo/src/lib.rs"
		integration  = "crates/demo/tests/demo.rs"
		existingUnit = `rust_test(
    name = "demo_test",
    crate = ":demo",
)
`
		handwrittenUnit = "rust_test(\n    name = \"checks\",\n    crate = \":demo\",\n)\n\n"
		otherCrate      = "rust_test(\n    name = \"demo_test\",\n    crate = \"//crates/other\",\n)\n"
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
		{
			name:  "adopted unit test beside a test of another crate",
			files: map[string]string{lib: tested, integration: tested},
			build: handwrittenUnit + otherCrate,
			want:  map[string]string{"checks": ":demo", "demo_test": "//crates/other", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "adopted unit test beside a test of another crate without an integration test",
			files: map[string]string{lib: tested},
			build: handwrittenUnit + otherCrate,
			want:  map[string]string{"checks": ":demo", "demo_test": "//crates/other"},
		},
		{
			name:  "integration test named like a test of another crate",
			files: map[string]string{integration: tested},
			build: otherCrate,
			want:  map[string]string{"demo_test": "//crates/other", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "integration test named like a test of a computed crate",
			files: map[string]string{integration: tested},
			build: "rust_test(\n    name = \"demo_test\",\n    crate = select({\"//conditions:default\": \"//crates/other\"}),\n)\n",
			want:  map[string]string{"demo_test": "", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "kept test of a removed file",
			files: map[string]string{integration: tested},
			build: "# keep\nrust_test(\n    name = \"demo_test\",\n    srcs = [\"tests/gone.rs\"],\n    crate_root = \"tests/gone.rs\",\n)\n",
			want:  map[string]string{"demo_test": "tests/gone.rs", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name: "integration test moved to a directory",
			files: map[string]string{
				"crates/demo/Cargo.toml":         "[package]\nname = \"demo\"\nedition = \"2021\"\n[[test]]\nname = \"demo_test\"\npath = \"tests/demo/main.rs\"\n",
				lib:                              "pub fn plain() {}\n",
				"crates/demo/tests/demo/main.rs": tested,
			},
			build: "rust_test(\n    name = \"demo_test\",\n    srcs = [\"tests/demo.rs\"],\n    crate_root = \"tests/demo.rs\",\n)\n",
			want:  map[string]string{"demo_test": "tests/demo/main.rs"},
		},
		{
			name:  "integration tests with swapped names",
			files: map[string]string{integration: tested, "crates/demo/tests/smoke.rs": tested},
			build: "rust_test(\n    name = \"demo_test\",\n    srcs = [\"tests/smoke.rs\"],\n    crate_root = \"tests/smoke.rs\",\n)\n",
			want:  map[string]string{"demo_test": "tests/smoke.rs", "demo_integration_test": "tests/demo.rs"},
		},
		{
			name:  "integration test with a labelled root",
			files: map[string]string{integration: tested},
			build: "rust_test(\n    name = \"checks\",\n    srcs = [\"tests/demo.rs\"],\n    crate_root = \":tests/demo.rs\",\n)\n",
			want:  map[string]string{"checks": "tests/demo.rs"},
		},
	}
	for _, crate := range siblingSpellings {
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
			name:  "adopted unit test of crate " + crate + " beside a test of another crate",
			files: map[string]string{lib: tested, integration: tested},
			build: strings.Replace(handwrittenUnit, ":demo", crate, 1) + otherCrate,
			want:  map[string]string{"checks": ":demo", "demo_test": "//crates/other", "demo_integration_test": "tests/demo.rs"},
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
			pkg := newTestPackage(t, newTestRepo(t, tc.files), tc.files, tc.build)
			first := pkg.generate(t, tc.build)
			got := make(map[string]string)
			for _, r := range pkg.tests(t, first) {
				got[r.Name()] = r.AttrString("crate") + effectiveCrateRoot(r)
			}
			if !maps.Equal(got, tc.want) {
				t.Errorf("tests = %v, want %v", got, tc.want)
			}
			if second := pkg.generate(t, first); second != first {
				t.Errorf("second run changed the BUILD file from\n%s\nto\n%s", first, second)
			}
		})
	}
}

const mappedKind = "company_test"

type testPackage struct {
	config  *config.Config
	kinds   map[string]rule.KindInfo
	regular []string
}

func newTestRepo(t *testing.T, files map[string]string) *config.Config {
	t.Helper()
	repo := &config.Config{RepoRoot: t.TempDir(), RepoName: "workspace", Exts: map[string]any{}}
	fixture.WriteAll(t, repo.RepoRoot, files)
	common.CacheDirs(repo)
	return repo
}

func newTestPackage(t *testing.T, repo *config.Config, files map[string]string, build string) testPackage {
	t.Helper()
	pkg := testPackage{config: repo.Clone(), kinds: maps.Clone(rustKinds)}
	if _, ok := files["crates/demo/Cargo.toml"]; ok {
		pkg.regular = []string{"Cargo.toml"}
	}
	if len(pkg.rules(t, build, mappedKind)) > 0 {
		pkg.config.KindMap = map[string]config.MappedKind{testKind: {FromKind: testKind, KindName: mappedKind}}
		pkg.kinds[mappedKind] = rustKinds[testKind]
	}
	return pkg
}

func (p testPackage) load(t *testing.T, build string) *rule.File {
	t.Helper()
	file, err := rule.LoadData("BUILD.bazel", "crates/demo", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	return file
}

func (p testPackage) rules(t *testing.T, build string, kinds ...string) []*rule.Rule {
	t.Helper()
	return slices.DeleteFunc(p.load(t, build).Rules, func(r *rule.Rule) bool { return !slices.Contains(kinds, r.Kind()) })
}

func (p testPackage) tests(t *testing.T, build string) []*rule.Rule {
	t.Helper()
	return p.rules(t, build, testKind, mappedKind)
}

func (p testPackage) generate(t *testing.T, build string) string {
	t.Helper()
	p.config = p.config.Clone()
	p.config.Exts = map[string]any{}
	common.CacheDirs(p.config)
	file := p.load(t, build)
	l := &rustLang{}
	result := l.GenerateRules(withSubdirs(language.GenerateArgs{
		Config:       p.config,
		Dir:          filepath.Join(p.config.RepoRoot, "crates", "demo"),
		Rel:          "crates/demo",
		File:         file,
		RegularFiles: p.regular,
	}))
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v for\n%s", l.errors, build)
	}
	for _, r := range result.Gen {
		if mapped, ok := p.config.KindMap[r.Kind()]; ok {
			r.SetKind(mapped.KindName)
		}
	}
	merger.MergeFile(file, result.Empty, result.Gen, merger.PreResolve, p.kinds, nil)
	return string(file.Format())
}

func (p testPackage) subject(t *testing.T, build string, r *rule.Rule) string {
	t.Helper()
	crate := r.Attr("crate")
	if crate == nil {
		return strings.TrimPrefix(effectiveCrateRoot(r), ":")
	}
	name, sibling := common.SiblingName(p.config, "crates/demo", r.AttrString("crate"))
	if !sibling {
		return bzl.FormatString(crate)
	}
	for _, target := range p.rules(t, build, libraryKind, binaryKind) {
		if target.Name() == name {
			return effectiveCrateRoot(target)
		}
	}
	return "missing.rs"
}

var siblingSpellings = []string{":demo", "demo", "//crates/demo", "//crates/demo:demo", "@//crates/demo", "@//crates/demo:demo", "@@//crates/demo:demo", "@workspace//crates/demo"}

const randomLayouts = 200

func TestRandomLayouts(t *testing.T) {
	random := rand.New(rand.NewPCG(19658, 1))
	repos := map[string]*config.Config{}
	for layout := range randomLayouts {
		checkRandomLayout(t, random, repos, layout)
	}
}

func FuzzRandomLayouts(f *testing.F) {
	f.Add(uint64(497))
	f.Add(uint64(0))
	f.Fuzz(func(t *testing.T, seed uint64) {
		checkRandomLayout(t, rand.New(rand.NewPCG(19658, seed)), map[string]*config.Config{}, 0)
	})
}

func checkRandomLayout(t *testing.T, random *rand.Rand, repos map[string]*config.Config, layout int) {
	const tested = "#[test]\nfn works() {}\n"
	pick := func(from ...string) string { return from[random.IntN(len(from))] }
	files := map[string]string{"crates/other/src/lib.rs": tested}
	write := func(name, content string) { files["crates/demo/"+name] = content }
	switch random.IntN(4) {
	case 0:
		write("src/lib.rs", "pub fn plain() {}\n")
	case 1:
		write("src/lib.rs", "#[cfg(test)]\nmod checks;\n")
		write("src/checks.rs", tested)
	default:
		write("src/lib.rs", tested)
	}
	if random.IntN(3) == 0 {
		write("src/main.rs", pick("fn main() {}\n", "fn main() {}\n"+tested))
	}
	roots := []string{"src/lib.rs", "src/main.rs", "tests/gone.rs"}
	for _, stem := range []string{"demo", "demo_unit", "demo_bin", "login"} {
		root := "tests/" + stem + ".rs"
		roots = append(roots, root)
		if random.IntN(3) == 0 {
			write(root, tested)
		}
	}
	if random.IntN(3) == 0 {
		write("Cargo.toml", "[package]\nname = \"demo\"\nedition = \"2021\"\n")
	}
	var build strings.Builder
	libraries := []string{"", "core", "demo"}
	if files["crates/demo/src/main.rs"] != "" {
		libraries = libraries[:2]
	}
	if name := pick(libraries...); name != "" {
		fmt.Fprintf(&build, "rust_library(\n    name = %q,\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n\n", name)
	}
	names := []string{"demo_test", "demo_unit_test", "demo_integration_test", "demo_bin_test", "login_test", "checks", "slow"}
	random.Shuffle(len(names), func(i, j int) { names[i], names[j] = names[j], names[i] })
	for _, name := range names[:random.IntN(5)] {
		if random.IntN(12) == 0 {
			build.WriteString("# keep\n")
		}
		fmt.Fprintf(&build, "rust_test(\n    name = %q,\n", name)
		switch random.IntN(6) {
		case 0:
			fmt.Fprintf(&build, "    srcs = [%q],\n", pick(roots...))
		case 1:
			root := pick(roots...)
			fmt.Fprintf(&build, "    srcs = [%q],\n    crate_root = %q,\n", root, pick(root, ":"+root))
		case 2:
			fmt.Fprintf(&build, "    crate = select({\"//conditions:default\": %q}),\n", pick(":demo", "//crates/other"))
		default:
			fmt.Fprintf(&build, "    crate = %q,\n", pick(append(siblingSpellings, "//crates/other", ":core", ":demo_bin")...))
		}
		if random.IntN(2) == 0 {
			build.WriteString("    size = \"large\",\n")
		}
		if random.IntN(3) > 0 {
			fmt.Fprintf(&build, "    args = [%q],\n", name)
		}
		build.WriteString(")\n\n")
	}
	tree := fmt.Sprint(files)
	if repos[tree] == nil {
		repos[tree] = newTestRepo(t, files)
	}
	pkg := newTestPackage(t, repos[tree], files, build.String())
	before := pkg.load(t, build.String()).Format()
	first := pkg.generate(t, build.String())
	if second := pkg.generate(t, first); second != first {
		t.Fatalf("layout %d: files %v: second run changed\n%s\nto\n%s\nwritten:\n%s", layout, slices.Sorted(maps.Keys(files)), first, second, before)
	}
	after := pkg.tests(t, first)
	for _, old := range pkg.tests(t, build.String()) {
		args := old.AttrStrings("args")
		subject := pkg.subject(t, first, old)
		if args == nil || strings.HasSuffix(subject, ".rs") && files["crates/demo/"+subject] == "" {
			continue
		}
		at := slices.IndexFunc(after, func(r *rule.Rule) bool { return slices.Equal(r.AttrStrings("args"), args) })
		if at < 0 || after[at].Name() != old.Name() || pkg.subject(t, first, after[at]) != subject {
			t.Fatalf("layout %d: files %v: test %s of %s was taken over:\n%s\nwritten:\n%s", layout, slices.Sorted(maps.Keys(files)), old.Name(), subject, first, before)
		}
	}
}

func TestAHandNamedUnitTestFollowsTheManifestEdition(t *testing.T) {
	files := map[string]string{
		"crates/demo/Cargo.toml":    "[package]\nname = \"demo\"\nedition = \"2021\"\n",
		"crates/demo/src/lib.rs":    "#[cfg(test)]\nmod checks;\n",
		"crates/demo/src/checks.rs": "#[test]\nfn works() {}\n",
	}
	library := "rust_library(\n    name = \"core\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n\n"
	build := library + "rust_test(\n    name = \"checks\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n    edition = \"2018\",\n)\n"
	pkg := newTestPackage(t, newTestRepo(t, files), files, build)
	tests := pkg.tests(t, pkg.generate(t, build))
	at := slices.IndexFunc(tests, func(r *rule.Rule) bool { return r.Name() == "checks" })
	if at < 0 || tests[at].AttrString("edition") != "2021" {
		for _, r := range tests {
			t.Log(r.Name(), r.Kind(), r.AttrString("edition"), r.AttrString("crate_root"), r.AttrString("crate"))
		}
		t.Errorf("checks did not follow the manifest edition")
	}
}
