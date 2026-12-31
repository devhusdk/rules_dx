package common

import (
	"context"
	"fmt"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
)

const testGoMod = `module example.com/app

go 1.22

require (
	github.com/google/go-cmp v0.6.0
	github.com/foo/bar/v2 v2.1.0
	github.com/foo/bar/v2/sub v0.1.0
	github.com/ind/only v1.0.0 // indirect
	example.com/local v0.0.0
	gopkg.in/yaml.v3 v3.0.1
)

replace example.com/local => ../local

replace github.com/google/go-cmp/unused => ../unused
`

const testMavenLock = `{
  "version": "2",
  "packages": {
    "com.google.guava:guava": ["com.google.common.base", "com.google.common.collect"],
    "junit:junit": ["org.junit", "junit.framework"],
    "org.junit.jupiter:junit-jupiter-api": ["org.junit.jupiter.api"],
    "com.split:one": ["com.split.shared"],
    "com.split:two-x": ["com.split.shared"],
    "io.netty:netty-transport-native-epoll:jar:linux-x86_64": ["io.netty.channel.epoll"]
  }
}`

func externalConfig(t *testing.T) (*config.Config, string) {
	t.Helper()
	root := t.TempDir()
	cfg := config.New()
	cfg.RepoRoot = root
	return cfg, root
}

func directiveFile(t *testing.T, pkg, content string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("BUILD.bazel", pkg, []byte(content))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func labelStrings(labels []label.Label) string {
	var out []string
	for _, l := range labels {
		out = append(out, l.String())
	}
	return strings.Join(out, ",")
}

func TestConfigureExternalDirectiveErrors(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "bad/go.mod", "require (\n")
	dotFile(t, root, "other.lock.json", `{"ecosystem": "cobol"}`)
	errs := Messages(ConfigureExternal(cfg, "app", directiveFile(t, "app", strings.Join([]string{
		"# gazelle:dx_external go",
		"# gazelle:dx_external cobol x.lock",
		"# gazelle:dx_external go go.mod repo",
		"# gazelle:dx_external maven missing.json",
		"# gazelle:dx_external go bad/go.mod",
		"# gazelle:dx_external maven off maven",
		"# gazelle:dx_external go bad",
		"# gazelle:dx_external hex other.lock.json",
		"# gazelle:dx_external nuget other.lock.json",
		"# gazelle:dx_external cpan other.lock.json",
		"",
	}, "\n"))))
	want := []string{
		"malformed", `unsupported ecosystem "cobol"`, "takes no repo", "missing.json: no such file", "bad/go.mod", "off takes no repo", " bad: is a directory",
		`lock of ecosystem "cobol", not "hex"`, `lock of ecosystem "cobol", not "nuget"`, `lock of ecosystem "cobol", not "cpan"`,
	}
	if len(errs) != len(want) {
		t.Fatalf("errors = %v", errs)
	}
	for i, w := range want {
		if !strings.HasPrefix(errs[i], "dx_external: //app: ") || !strings.Contains(errs[i], w) {
			t.Errorf("error %d = %q, want %q", i, errs[i], w)
		}
	}
	if again := ConfigureExternal(cfg, "app", directiveFile(t, "app", "# gazelle:dx_external go\n")); again != nil {
		t.Errorf("second configure of the same rel = %v", again)
	}
}

func TestConfigureExternalDiscoveryAndInheritance(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "mod/go.mod", testGoMod)
	dotFile(t, root, "mod/bad/go.mod", "require (\n")
	dotFile(t, root, "third_party/a.json", testMavenLock)
	dotFile(t, root, "third_party/b.json", `{"packages": {"org.other:lib": ["org.other"]}}`)

	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(cfg, "go", "github.com/google/go-cmp/cmp"); got != nil {
		t.Errorf("root without go.mod resolved %v", got)
	}

	mod := cfg.Clone()
	if errs := ConfigureExternal(mod, "mod", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(mod, "go", "github.com/google/go-cmp/cmp"); labelStrings(got) != "@com_github_google_go_cmp//cmp" {
		t.Errorf("discovered go.mod gives %v", got)
	}
	if got, _ := ExternalLabels(cfg, "go", "github.com/google/go-cmp/cmp"); got != nil {
		t.Errorf("child mutated the parent: %v", got)
	}

	child := mod.Clone()
	if errs := ConfigureExternal(child, "mod/sub", nil); errs != nil {
		t.Fatal(errs)
	}
	if got := externalSources(child, "go"); !slices.Equal(got, []string{"mod/go.mod"}) {
		t.Errorf("inherited sources = %v", got)
	}

	bad := mod.Clone()
	if errs := Messages(ConfigureExternal(bad, "mod/bad", nil)); len(errs) != 1 || !strings.HasPrefix(errs[0], "cannot read the manifest: ") || !strings.HasSuffix(errs[0], "(mod/bad/go.mod)") {
		t.Errorf("an unparsable discovered file reported %q, want it named once", errs)
	}
	below := bad.Clone()
	if errs := ConfigureExternal(below, "mod/bad/sub", nil); errs != nil {
		t.Errorf("a folder below an unparsable file reported it again: %v", errs)
	}
	for _, c := range []*config.Config{bad, below} {
		if got, hint := ExternalLabels(c, "go", "github.com/google/go-cmp/cmp"); got != nil || !strings.HasSuffix(hint, "(mod/bad/go.mod)") {
			t.Errorf("below an unparsable file the import gives %v with hint %q, want the file named and no label", got, hint)
		}
	}
	dotFile(t, root, "mod/bad/fixed/go.mod", testGoMod)
	fixed := bad.Clone()
	if errs := ConfigureExternal(fixed, "mod/bad/fixed", nil); errs != nil {
		t.Errorf("a readable file below an unparsable one reported %v", errs)
	}
	if got, _ := ExternalLabels(fixed, "go", "github.com/google/go-cmp/cmp"); labelStrings(got) != "@com_github_google_go_cmp//cmp" {
		t.Errorf("a readable file below an unparsable one gives %v", got)
	}
	for directive, want := range map[string]string{"off": "", "mod/go.mod": "@com_github_google_go_cmp//cmp"} {
		chosen := mod.Clone()
		if errs := ConfigureExternal(chosen, "mod/bad", directiveFile(t, "mod/bad", "# gazelle:dx_external go "+directive+"\n")); errs != nil {
			t.Errorf("dx_external go %s still reported the file it replaces: %v", directive, errs)
		}
		if got, _ := ExternalLabels(chosen, "go", "github.com/google/go-cmp/cmp"); labelStrings(got) != want {
			t.Errorf("dx_external go %s gives %v, want %q", directive, got, want)
		}
	}

	off := mod.Clone()
	if errs := ConfigureExternal(off, "mod/off", directiveFile(t, "mod/off", "# gazelle:dx_external go off\n")); errs != nil {
		t.Fatal(errs)
	}
	if got := externalSources(off, "go"); got != nil {
		t.Errorf("off kept %v", got)
	}

	multi := cfg.Clone()
	errs := ConfigureExternal(multi, "jvm", directiveFile(t, "jvm", "# gazelle:dx_external maven third_party/a.json\n# gazelle:dx_external maven //third_party/b.json hub\n"))
	if errs != nil {
		t.Fatal(errs)
	}
	if got := externalSources(multi, "maven"); !slices.Equal(got, []string{"third_party/a.json", "third_party/b.json"}) {
		t.Errorf("repeated lines = %v", got)
	}
	if got, _ := ExternalLabels(multi, "maven", "org.other.Thing"); labelStrings(got) != "@hub//:org_other_lib" {
		t.Errorf("second source = %v", got)
	}

	replaced := multi.Clone()
	if replaceErrs := ConfigureExternal(replaced, "jvm/sub", directiveFile(t, "jvm/sub", "# gazelle:dx_external maven third_party/b.json\n")); replaceErrs != nil {
		t.Fatal(replaceErrs)
	}
	if got := externalSources(replaced, "maven"); !slices.Equal(got, []string{"third_party/b.json"}) {
		t.Errorf("replaced sources = %v", got)
	}
	if got := externalSources(multi, "maven"); len(got) != 2 {
		t.Errorf("replacement mutated the parent: %v", got)
	}
}

func TestExternalGoMod(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "go.mod", testGoMod)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for _, tc := range []struct{ imp, want, hint string }{
		{"github.com/google/go-cmp/cmp", "@com_github_google_go_cmp//cmp", ""},
		{"github.com/google/go-cmp/cmp/cmpopts", "@com_github_google_go_cmp//cmp/cmpopts", ""},
		{"github.com/google/go-cmp/unused/x", "@com_github_google_go_cmp//unused/x", ""},
		{"github.com/foo/bar/v2", "@com_github_foo_bar_v2//:bar", ""},
		{"github.com/foo/bar/v2/x", "@com_github_foo_bar_v2//x", ""},
		{"github.com/foo/bar/v2/sub/y", "@com_github_foo_bar_v2_sub//y", ""},
		{"gopkg.in/yaml.v3", "@in_gopkg_yaml_v3//:yaml_v3", ""},
		{"github.com/ind/only/pkg", "", "only an indirect require"},
		{"example.com/local/pkg", "", ""},
		{"example.com/app/inner", "", ""},
		{"github.com/google/go-cmpx", "", ""},
	} {
		got, hint := ExternalLabels(cfg, "go", tc.imp)
		if labelStrings(got) != tc.want || !strings.Contains(hint, tc.hint) || (tc.hint == "" && hint != "") {
			t.Errorf("%s: labels = %v hint = %q, want %q %q", tc.imp, got, hint, tc.want, tc.hint)
		}
	}
}

func TestExternalGoWork(t *testing.T) {
	const tagged = `go_deps = use_extension("@rules_dx//go:extensions.bzl", "go_deps", isolate = True)
go_deps.from_file(go_work = "//svc:go.work")
use_repo(go_deps, com_github_a_b_svc = "com_github_a_b")
`
	files := map[string]string{
		"svc/go.work":     "use (\n\t./api\n\t./core\n)\n",
		"svc/api/go.mod":  "module example.com/api\n\nrequire example.com/core v0.0.0\n",
		"svc/core/go.mod": "module example.com/core\n\nrequire github.com/a/b v1.0.0\n",
	}
	for _, tc := range []struct {
		name, module, work, want, refused string
	}{
		{name: "every module it uses is read", module: tagged, work: files["svc/go.work"], want: "@com_github_a_b_svc//c"},
		{name: "a file that does not parse", module: tagged, work: "use (\n", refused: "cannot read svc/go.work, the go_work of go_deps.from_file"},
		{name: "a module that is missing", module: tagged, work: "use ./gone\n", refused: "names the lock svc/gone/go.mod, which does not exist"},
		{name: "a computed label", module: strings.Replace(tagged, `"//svc:go.work"`, "WORK", 1), refused: "cannot read go_work of go_deps.from_file"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			for rel, text := range files {
				dotFile(t, root, rel, text)
			}
			dotFile(t, root, "svc/go.work", tc.work)
			dotFile(t, root, "MODULE.bazel", tc.module)
			errs := ConfigureExternal(cfg, "", nil)
			got, hint := ExternalLabels(cfg, "go", "github.com/a/b/c")
			if text := fmt.Sprint(errs, hint); !strings.Contains(text, tc.refused) {
				t.Errorf("got %q, want %q", text, tc.refused)
			}
			if labelStrings(got) != tc.want {
				t.Errorf("labels = %v, want %q", got, tc.want)
			}
		})
	}
}

func TestExternalMaven(t *testing.T) {
	for _, tc := range []struct{ coord, want string }{
		{"com.google.guava:guava", "com_google_guava_guava"},
		{"org.scala-lang:scala-library", "org_scala_lang_scala_library"},
		{"io.netty:netty-transport-native-epoll:jar:linux-x86_64", "io_netty_netty_transport_native_epoll_linux_x86_64"},
		{"a.b:c:jar:sources", "a_b_c"},
		{"a.b:c:zip", "a_b_c"},
		{"a.b:c:zip:cls", "a_b_c_zip_cls"},
	} {
		if got := MavenTargetName(tc.coord); got != tc.want {
			t.Errorf("%s: target = %q, want %q", tc.coord, got, tc.want)
		}
	}
	cfg, root := externalConfig(t)
	dotFile(t, root, "maven_install.json", testMavenLock)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for _, tc := range []struct{ imp, want string }{
		{"com.google.common.collect.ImmutableList", "@maven//:com_google_guava_guava"},
		{"com.google.common.collect.ImmutableList.Builder", "@maven//:com_google_guava_guava"},
		{"com.google.common.base.*", "@maven//:com_google_guava_guava"},
		{"com.google.common.collect", "@maven//:com_google_guava_guava"},
		{"org.junit.jupiter.api.Test", "@maven//:org_junit_jupiter_junit_jupiter_api"},
		{"org.junit.jupiter.engine.Thing", ""},
		{"org.junit.Assert.assertEquals", "@maven//:junit_junit"},
		{"io.netty.channel.epoll.Epoll", "@maven//:io_netty_netty_transport_native_epoll_linux_x86_64"},
		{"com.split.shared.Thing", "@maven//:com_split_one,@maven//:com_split_two_x"},
		{"com.google.common.Other", ""},
	} {
		got, _ := ExternalLabels(cfg, "maven", tc.imp)
		if labelStrings(got) != tc.want {
			t.Errorf("%s: labels = %v, want %q", tc.imp, got, tc.want)
		}
	}
	if errs := ConfigureExternal(config.New(), "x", directiveFile(t, "x", "# gazelle:dx_external maven "+root+"/../nope.json\n")); len(errs) != 1 {
		t.Errorf("missing file errors = %v", errs)
	}
	dotFile(t, root, "old.json", `{"artifacts": {}}`)
	sub := cfg.Clone()
	if errs := Messages(ConfigureExternal(sub, "sub", directiveFile(t, "sub", "# gazelle:dx_external maven old.json\n"))); len(errs) != 1 || !strings.Contains(errs[0], "no packages map") {
		t.Errorf("lock without packages = %v", errs)
	}
}

func TestExternalElsewhereNamesTheDirective(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "third_party/maven_install.json", testMavenLock)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	lock := cfg.Clone()
	if errs := ConfigureExternal(lock, "third_party", nil); errs != nil {
		t.Fatal(errs)
	}
	app := cfg.Clone()
	if errs := ConfigureExternal(app, "app", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(app, "maven", "com.google.common.base.Joiner"); got != nil {
		t.Fatalf("labels = %v, want none outside third_party", got)
	}
	want := `third_party/maven_install.json provides it; add "# gazelle:dx_external maven third_party/maven_install.json maven" to BUILD.bazel`
	if got := ExternalElsewhere(app, "maven", "com.google.common.base.Joiner"); got != want {
		t.Errorf("hint = %q, want %q", got, want)
	}
	if got := ExternalElsewhere(app, "maven", "com.example.Nothing"); got != "" {
		t.Errorf("hint for an unknown import = %q, want none", got)
	}
	if got := ExternalElsewhere(lock, "maven", "com.google.common.base.Joiner"); got != "" {
		t.Errorf("hint where the lock is in effect = %q, want none", got)
	}
}

func TestExternalMavenSharedPackages(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "maven_install.json", `{
  "packages": {
    "a:direct": ["org.shared"], "a:other": ["org.shared"], "a:left": ["org.members", "org.shared"], "a:right": ["org.members", "org.shared"], "a:alone": ["org.alone"], "a:flat": ["flat"],
    "org.own:annotations": ["org.own.annotations"], "com.fat:embeddable": ["org.own.annotations"]
  },
  "split_package_classes": {
    "a:direct": {"org.shared": ["Twice"]},
    "a:other": {"org.shared": ["Once", "Twice", "topLevel"]},
    "a:left": {"org.members": ["Named", "package"], "org.shared": ["Both"]},
    "a:right": {"org.members": ["Other"], "org.shared": ["Both"]}
  }
}`)
	dotFile(t, root, "gradle/libs.versions.toml", "[libraries]\ndirect = \"a:direct:1\"\nleft = \"a:left:1\"\nright = \"a:right:1\"\n")
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	const listed = "@maven//:a_direct,@maven//:a_left,@maven//:a_right"
	for _, tc := range []struct{ imp, want string }{
		{"org.shared.Once", "@maven//:a_other"},
		{"org.shared.Once.Inner", "@maven//:a_other"},
		{"org.shared.topLevel", "@maven//:a_other"},
		{"org.shared.Twice", "@maven//:a_direct"},
		{"org.shared.Both", "@maven//:a_left,@maven//:a_right"},
		{"org.shared.Unlisted", listed},
		{"org.shared.*", listed},
		{"org.members.Other", "@maven//:a_right"},
		{"org.members.inThePackageObject", "@maven//:a_left"},
		{"org.members.*", "@maven//:a_left"},
		{"org.alone.Any", "@maven//:a_alone"},
		{"flat.topLevel", "@maven//:a_flat"},
		{"flat.Type", "@maven//:a_flat"},
		{"flat.*", "@maven//:a_flat"},
		{"other.topLevel", ""},
		{"org.own.annotations.Nullable", "@maven//:org_own_annotations"},
		{"org.own.annotations.*", "@maven//:org_own_annotations"},
	} {
		if got, _ := ExternalLabels(cfg, "maven", tc.imp); labelStrings(got) != tc.want {
			t.Errorf("%s: labels = %q, want %q", tc.imp, labelStrings(got), tc.want)
		}
	}
}

func TestScalaImportsFromLowercaseObjects(t *testing.T) {
	const lock = `{
  "packages": {
    "o:cats-core": ["cats", "cats.syntax"], "o:cats-kernel": ["cats", "cats.kernel"], "o:circe-core": ["io.circe"]%s
  },
  "split_package_classes": {
    "o:cats-core": {"cats": ["Functor", "implicits", "package"]},
    "o:cats-kernel": {"cats": ["Eq"]}
  }
}`
	const core, generic = "@maven//:o_cats_core", "@maven//:o_circe_generic"
	const withGeneric = `, "o:circe-generic": ["io.circe.generic"]`
	for _, tc := range []struct{ name, libraries, imp, scala, java string }{
		{"object in a shared package", "", "cats.implicits.*", core, ""},
		{"member of an object in a shared package", "", "cats.implicits.toShow", core, ""},
		{"object in a package of one library", "", "cats.syntax.all.*", core, ""},
		{"member of an object", "", "cats.syntax.all.toFunctorOps", core, ""},
		{"object of another library", withGeneric, "io.circe.generic.semiauto.*", generic, ""},
		{"package", withGeneric, "io.circe.generic.*", generic, generic},
		{"missing library", "", "io.circe.generic.semiauto.*", "", ""},
		{"missing library below a shared package", "", "cats.effect.*", "", ""},
		{"class of a missing library", "", "io.circe.generic.JsonCodec", "", ""},
		{"unknown package", "", "other.thing.*", "", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, "maven_install.json", fmt.Sprintf(lock, tc.libraries))
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			for objects, want := range map[bool]string{true: tc.scala, false: tc.java} {
				if got, _ := writtenExternal(cfg, "maven", tc.imp, objects, nil, nil); labelStrings(got) != want {
					t.Errorf("objects %t: labels = %q, want %q", objects, labelStrings(got), want)
				}
			}
		})
	}
}

func TestKotlinTestAnnotationsComeFromTheFramework(t *testing.T) {
	const jupiter, junit = "@maven//:k_jupiter", "@maven//:k_junit"
	for _, tc := range []struct{ name, frameworks, imp, want string }{
		{"Jupiter", `"k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.Test", jupiter},
		{"JUnit 4", `"k:junit": ["kotlin.test.junit"]`, "kotlin.test.BeforeTest", junit},
		{"both", `"k:junit": ["kotlin.test.junit"], "k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.Test", jupiter},
		{"wildcard", `"k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.*", jupiter + ",@maven//:k_test"},
		{"assertion", `"k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.assertEquals", "@maven//:k_test"},
		{"none", `"k:other": ["other"]`, "kotlin.test.Test", "@maven//:k_test"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, "maven_install.json", `{"packages": {"k:test": ["kotlin.test"], `+tc.frameworks+`}}`)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			if got, _ := ExternalLabels(cfg, "maven", tc.imp); labelStrings(got) != tc.want {
				t.Errorf("labels = %q, want %q", labelStrings(got), tc.want)
			}
		})
	}
}

func TestCatalogSettlesSharedPackages(t *testing.T) {
	for _, tc := range []struct{ name, catalog, want, unread string }{
		{"table module", "[libraries]\none = { module = \"com.split:one\", version = \"1\" }\n", "@maven//:com_split_one", ""},
		{"group and name", "[libraries]\none = { group = \"com.split\", name = \"two-x\" }\n", "@maven//:com_split_two_x", ""},
		{"short form", "[libraries]\none = \"com.split:one:1\"\n", "@maven//:com_split_one", ""},
		{"neither", "[libraries]\nguava = \"com.google.guava:guava:1\"\n", "@maven//:com_split_one,@maven//:com_split_two_x", ""},
		{"both", "[libraries]\none = \"com.split:one:1\"\ntwo = \"com.split:two-x:1\"\n", "@maven//:com_split_one,@maven//:com_split_two_x", ""},
		{"broken", "[libraries\n", "", "third_party/gradle/libs.versions.toml"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			dotFile(t, root, "third_party/maven_install.json", testMavenLock)
			dotFile(t, root, "third_party/gradle/libs.versions.toml", tc.catalog)
			manifest, err := loadExternal(externalParsers["maven"], filepath.Join(root, "third_party", "maven_install.json"), "third_party/maven_install.json")
			if tc.unread != "" {
				if err == nil || !strings.Contains(err.Error(), tc.unread) {
					t.Fatalf("err = %v, want one about %s", err, tc.unread)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			labels, _ := manifest.Lookup("maven", "com.split.shared.X")
			var got []string
			for _, l := range labels {
				got = append(got, l.String())
			}
			if strings.Join(got, ",") != tc.want {
				t.Errorf("got %v, want %s", got, tc.want)
			}
		})
	}
}

func newExternalDotLang() *SingleLang {
	spec := dotSpec()
	spec.Candidates = JVMCandidates
	spec.External = "maven"
	return NewSingleLang(spec)
}

func TestResolveSingleExternal(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "maven_install.json", testMavenLock)
	l := newExternalDotLang()
	if got := strings.Join(l.KnownDirectives(), ","); got != "dx_ignore_import,dx_external" {
		t.Errorf("directives = %q", got)
	}
	l.Before(context.Background())
	cfg := resolveConfig(t, root, "# gazelle:resolve dot dot com.google.common.collect.Mapped //mapped:dep\n")
	l.Configure(cfg, "", nil)
	l.Configure(cfg, "app", directiveFile(t, "app", "# gazelle:dx_ignore_import dot com.google.common.collect.Ignored\n"))
	index := resolverIndex(l, struct{ pkg, name string }{"lib/local", "com.google.common.base"})
	from := label.New("", "app", "app")
	for _, tc := range []struct{ imp, want string }{
		{"com.google.common.collect.Mapped", "//mapped:dep"},
		{"com.google.common.collect.Ignored", ""},
		{"com.google.common.base.Strings", "//lib/local:com.google.common.base"},
		{"com.google.common.collect.ImmutableList", "@maven//:com_google_guava_guava"},
	} {
		r := rule.NewRule(dotKind, "app")
		l.Resolve(cfg, index, nil, r, WrapImportSet([]string{tc.imp}), from)
		if got := strings.Join(r.AttrStrings("deps"), ","); got != tc.want {
			t.Errorf("%s: deps = %q, want %q", tc.imp, got, tc.want)
		}
	}
	if len(l.errors) != 0 {
		t.Fatalf("errors = %v", l.errors)
	}
	if entry := MatchingIgnore(cfg, dotLanguage, "com.google.common.collect.Ignored"); entry == nil || !entry.Used() {
		t.Errorf("ignore was not marked used: %+v", entry)
	}
	l.Resolve(cfg, index, nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{"com.split.shared.X", "org.nothing.Y"}), from)
	if len(l.errors) != 2 || !strings.Contains(l.errors[0].Message, "ambiguous import") || !strings.Contains(l.errors[0].Message, "@maven//:com_split_one, @maven//:com_split_two_x") || !strings.Contains(l.errors[1].Message, `unresolved import "org.nothing.Y"`) {
		t.Errorf("errors = %v", l.errors)
	}
}

func TestExternalPythonUVLock(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "uv.lock", `version = 1

[[package]]
name = "My_Pkg"
version = "1.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "zope.interface"
version = "7.0"
source = { registry = "https://pypi.org/simple" }

[[package]]
name = "app"
version = "0.1.0"
source = { virtual = "." }
`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	for imp, want := range map[string]string{"my_pkg": "@pypi//my_pkg", "my_pkg.sub": "@pypi//my_pkg", "zope_interface": "@pypi//zope_interface", "app": "", "other": ""} {
		got, _ := ExternalLabels(cfg, "python", imp)
		if labelStrings(got) != want {
			t.Errorf("%s: got %v, want %q", imp, got, want)
		}
	}
}

func TestExternalNpmLockDirs(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "package.json", `{"dependencies":{"react":"1"},"devDependencies":{"@scope/pkg":"1"}}`)
	dotFile(t, root, "sub/package.json", `{"dependencies":{"vue":"1"}}`)
	dotFile(t, root, "web/package.json", `{"dependencies":{"vite":"1"}}`)
	dotFile(t, root, "web/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	sub := cfg.Clone()
	if errs := ConfigureExternal(sub, "sub", nil); errs != nil {
		t.Fatal(errs)
	}
	web := cfg.Clone()
	if errs := ConfigureExternal(web, "web", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(web, "npm", "vite"); labelStrings(got) != "//web:node_modules/vite" {
		t.Errorf("vite: got %v", got)
	}
	for imp, want := range map[string]string{"react": "//:node_modules/react", "react/jsx-runtime": "//:node_modules/react", "@scope/pkg/x": "//:node_modules/@scope/pkg", "vue": ""} {
		got, _ := ExternalLabels(sub, "npm", imp)
		if labelStrings(got) != want {
			t.Errorf("%s: got %v, want %q", imp, got, want)
		}
	}
}

func TestExternalNpmWorkspaceImporters(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "web/package.json", `{"dependencies":{"vite":"1"}}`)
	dotFile(t, root, "web/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	dotFile(t, root, "web/pnpm-workspace.yaml", "packages:\n  - 'apps/*'\n")
	dotFile(t, root, "web/apps/ui/package.json", `{"dependencies":{"react":"1"}}`)
	dotFile(t, root, "web/other/package.json", `{"dependencies":{"vue":"1"}}`)
	ui := cfg.Clone()
	if errs := ConfigureExternal(ui, "web/apps/ui", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(ui, "npm", "react"); labelStrings(got) != "//web/apps/ui:node_modules/react" {
		t.Errorf("react: got %v", got)
	}
	other := cfg.Clone()
	if errs := ConfigureExternal(other, "web/other", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(other, "npm", "vue"); got != nil {
		t.Errorf("non-importer vue: got %v", got)
	}
}

func TestExternalNpmTypesOfParentFolders(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "package.json", `{"dependencies":{"react":"1"},"devDependencies":{"@types/react":"1","@types/semver":"1","vitest":"2"}}`)
	dotFile(t, root, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	dotFile(t, root, "pnpm-workspace.yaml", "packages:\n  - 'libs/*'\n")
	dotFile(t, root, "libs/ui/package.json", `{"dependencies":{"semver":"1"},"devDependencies":{"@types/semver":"2"}}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	at := func(rel, build string) *config.Config {
		t.Helper()
		c := cfg.Clone()
		if errs := ConfigureExternal(c, rel, directiveFile(t, rel, build)); errs != nil {
			t.Fatal(errs)
		}
		return c
	}
	dotFile(t, root, "site/package.json", `{}`)
	dotFile(t, root, "site/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
	if got, _ := ExternalLabels(at("site", ""), "npm", "vitest"); got != nil {
		t.Errorf("vitest past another lock: got %v", got)
	}
	ui := at("libs/ui", "")
	for name, want := range map[string]string{
		"@types/semver": "//libs/ui:node_modules/@types/semver",
		"@types/react":  "//:node_modules/@types/react",
		"@types/vue":    "",
		"react":         "",
		"vitest":        "//:node_modules/vitest",
		"vitest/config": "//:node_modules/vitest",
	} {
		if got, _ := ExternalLabels(ui, "npm", name); labelStrings(got) != want {
			t.Errorf("%s: got %v, want %q", name, got, want)
		}
	}
	if got, _ := ExternalLabels(at("off", "# gazelle:dx_external npm off\n"), "npm", "@types/react"); got != nil {
		t.Errorf("npm off: got %v", got)
	}
}

func TestPnpmWorkspaceMemberSyntax(t *testing.T) {
	for _, tc := range []struct {
		name, yaml string
		in, out    []string
	}{
		{"comment", "packages:\n  - \"apps/*\" # front-ends\n", []string{"apps/ui"}, []string{"other"}},
		{"flow", "packages: ['apps/*', \"libs/*\"]  # all\n", []string{"apps/ui", "libs/core"}, []string{"other"}},
		{"flowOverLines", "packages: [\n  'apps/*',\n  \"libs/*\",\n]\n", []string{"apps/ui", "libs/core"}, []string{"other"}},
		{"quotedKey", "\"packages\":\n- apps/*\n", []string{"apps/ui"}, []string{"other"}},
		{"empty", "packages: []\n", nil, []string{"apps/ui"}},
		{"negation", "packages:\n  - 'apps/*'\n  - '!apps/skip'\n", []string{"apps/ui"}, []string{"apps/skip"}},
		{"bom", "\xEF\xBB\xBFpackages:\n  - apps/*\n", []string{"apps/ui"}, []string{"other"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			dotFile(t, root, "pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
			dotFile(t, root, "pnpm-workspace.yaml", tc.yaml)
			for _, rel := range append(append([]string{}, tc.in...), tc.out...) {
				dotFile(t, root, rel+"/package.json", "{}")
			}
			for _, rel := range tc.in {
				if member, err := IsPnpmWorkspaceMember(&config.Config{RepoRoot: root}, rel); !member || err != nil {
					t.Errorf("%s should be a member: %v", rel, err)
				}
			}
			for _, rel := range tc.out {
				if member, err := IsPnpmWorkspaceMember(&config.Config{RepoRoot: root}, rel); member || err != nil {
					t.Errorf("%s should not be a member: %v", rel, err)
				}
			}
		})
	}
}

func TestIsPnpmPackage(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "pnpm-lock.yaml", `lockfileVersion: '9.0'
importers:
  .:
    dependencies:
      tool:
        specifier: file:./tool
        version: file:tool
  docs:
    devDependencies:
      app:
        specifier: ^1
        version: link:..
`)
	for _, rel := range []string{"", "docs", "tool", "other"} {
		dotFile(t, root, path.Join(rel, "package.json"), "{}")
	}
	for rel, want := range map[string]bool{"": true, "tool": true, "docs": false, "other": false} {
		if got, err := IsPnpmPackage(&config.Config{RepoRoot: root}, rel); got != want || err != nil {
			t.Errorf("%q: %v %v, want %v", rel, got, err, want)
		}
	}
}

func TestExternalNpmBOM(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "package.json", "\xEF\xBB\xBF"+`{"dependencies":{"react":"1"}}`)
	dotFile(t, root, "deps/package.json", "\xEF\xBB\xBF"+`{"dependencies":{"vue":"1"}}`)
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(cfg, "npm", "react"); labelStrings(got) != "//:node_modules/react" {
		t.Errorf("discovered BOM package.json gives %v", got)
	}
	app := cfg.Clone()
	if errs := ConfigureExternal(app, "app", directiveFile(t, "app", "# gazelle:dx_external npm deps/package.json\n")); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(app, "npm", "vue"); labelStrings(got) != "//:node_modules/vue" {
		t.Errorf("directive BOM package.json gives %v", got)
	}
}

const testPubLock = `# Generated by pub
packages:
  collection:
    dependency: "direct main"
    description:
      name: collection
      url: "https://pub.dev"
    source: hosted
    version: "1.19.1"
  test:
    dependency: "direct dev"
    description:
      name: test
      url: "https://pub.dev"
    source: hosted
    version: "1.25.0"
  flutter:
    dependency: "direct main"
    description: flutter
    source: sdk
    version: "0.0.0"
  meta:
    dependency: transitive
    description:
      name: meta
      url: "https://pub.dev"
    source: hosted
    version: "1.9.0"
  local:
    dependency: "direct main"
    description:
      path: "../local"
      relative: true
    source: path
    version: "0.0.1"
sdks:
  dart: ">=3.0.0 <4.0.0"
`

func TestPubLockLookup(t *testing.T) {
	m, err := parsePubLockManifest([]byte(testPubLock), "pubspec.lock")
	if err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{"collection", "flutter", "test"} {
		got, hint := m.Lookup("pub_deps", name)
		if len(got) != 1 || got[0].String() != "@pub_deps//:"+name || hint != "" {
			t.Errorf("%s: got %v %q", name, got, hint)
		}
	}
	for name, want := range map[string]string{
		"meta":    "declare it in the pub manifest",
		"missing": "not in the lock",
		"local":   "path source",
	} {
		got, hint := m.Lookup("pub_deps", name)
		if len(got) != 0 || !strings.Contains(hint, want) {
			t.Errorf("%s: got %v %q, want hint %q", name, got, hint, want)
		}
	}
}

func TestPubLockMalformed(t *testing.T) {
	for name, tc := range map[string]struct{ content, want string }{
		"empty":            {"", "no packages: section"},
		"no packages":      {"sdks:\n  dart: \"x\"\n", "no packages: section"},
		"no source":        {"packages:\n  a:\n    dependency: \"direct main\"\n", "packages lack dependency or source: a"},
		"not key value":    {"packages:\n  a\n", "line 2: expected key: value"},
		"not a mapping":    {"packages:\n  a: 1.0.0\n", "line 2: package a must be a mapping"},
		"a package twice":  {"packages:\n  a:\n    source: hosted\n  \"a\":\n", "line 4: duplicate package a"},
		"field of nothing": {"packages:\n    source: hosted\n", "line 2: field outside a package"},
	} {
		if _, err := parsePubLockManifest([]byte(tc.content), "pubspec.lock"); err == nil || err.Error() != tc.want {
			t.Errorf("%s: got %v, want %q", name, err, tc.want)
		}
	}
}

func TestPubLockBadEntriesSorted(t *testing.T) {
	content := "packages:\n  c:\n    dependency: \"direct main\"\n  a:\n    version: \"1.0.0\"\n  b:\n    source: hosted\n"
	const want = "packages lack dependency or source: a, b, c"
	for i := range 20 {
		_, err := parsePubLockManifest([]byte(content), "pubspec.lock")
		if err == nil || err.Error() != want {
			t.Fatalf("run %d: got %v, want %q", i, err, want)
		}
	}
}

func TestResolveSingleMissingExternalHint(t *testing.T) {
	root := t.TempDir()
	l := newExternalDotLang()
	cfg := resolveConfig(t, root, "")
	index := resolverIndex(l)
	var hints []string
	spec := ResolveSpec{
		LanguageName:        dotLanguage,
		WantKind:            dotKind,
		Attr:                "deps",
		Unwrap:              UnwrapImportSet,
		MarkUsed:            func(string) bool { return false },
		External:            func(string) ([]label.Label, string) { return nil, "" },
		MissingExternalHint: func(pkg, name string) string { return "declare " + name + " for " + pkg },
		FailUnresolved:      func(_ label.Label, _, _, hint string) { hints = append(hints, hint) },
	}
	ResolveSingle(cfg, index, rule.NewRule(dotKind, "app"), WrapImportSet([]string{"chalk"}), label.New("", "app", "app"), spec)
	if strings.Join(hints, "|") != "declare chalk for app" {
		t.Errorf("hints = %q", hints)
	}
}

func TestExternalToolReposAreNotCandidatesForWorkspaceImports(t *testing.T) {
	cfg, root := externalConfig(t)
	dotFile(t, root, "third_party/maven_install.json", testMavenLock)
	dotFile(t, root, "third_party/tool/maven_install.json", `{"packages": {"com.google.guava:guava": ["com.google.common.collect"], "org.tool:lib": ["org.tool"]}}`)
	const directives = "# gazelle:dx_external maven third_party/tool/maven_install.json tool_maven\n# gazelle:dx_external maven third_party/maven_install.json\n"
	workspace := cfg.Clone()
	if errs := ConfigureExternal(workspace, "", directiveFile(t, "", directives)); errs != nil {
		t.Fatal(errs)
	}
	for _, tc := range []struct{ imp, want string }{
		{"com.google.common.collect.ImmutableList", "@maven//:com_google_guava_guava"},
		{"org.tool.Thing", "@tool_maven//:org_tool_lib"},
	} {
		if got, _ := ExternalLabels(workspace, "maven", tc.imp); labelStrings(got) != tc.want {
			t.Errorf("%s resolves to %q, want %q", tc.imp, labelStrings(got), tc.want)
		}
	}

	toolOwn := workspace.Clone()
	if errs := ConfigureExternal(toolOwn, "tool", directiveFile(t, "tool", "# gazelle:dx_external maven third_party/tool/maven_install.json tool_maven\n")); errs != nil {
		t.Fatal(errs)
	}
	if got, _ := ExternalLabels(toolOwn, "maven", "com.google.common.collect.ImmutableList"); labelStrings(got) != "@tool_maven//:com_google_guava_guava" {
		t.Errorf("tool package resolves to %q, want its own repo", labelStrings(got))
	}
}

func externalSources(c *config.Config, ecosystem string) []string {
	idx := inheritedExternal(c)
	if idx == nil {
		return nil
	}
	var out []string
	for _, src := range idx.sources[ecosystem] {
		out = append(out, src.Path)
	}
	return out
}

func TestExternalNpmNamesBrokenWorkspaceFile(t *testing.T) {
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  string
	}{
		{"missing", nil, ""},
		{"unreadable pnpm-workspace.yaml", map[string]string{"web/pnpm-workspace.yaml/child": ""}, "(web/pnpm-workspace.yaml)"},
		{"malformed pnpm-workspace.yaml", map[string]string{"web/pnpm-workspace.yaml": "packages: [\n"}, "(web/pnpm-workspace.yaml)"},
		{"malformed package.json", map[string]string{"web/package.json": "{"}, "(web/package.json)"},
		{"folder in place of pnpm-lock.yaml", map[string]string{"web/apps/ui/pnpm-lock.yaml/child": ""}, "(web/apps/ui/pnpm-lock.yaml)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, "web/pnpm-lock.yaml", "lockfileVersion: '9.0'\n")
			dotFile(t, root, "web/apps/ui/package.json", `{"dependencies":{"react":"1"}}`)
			for name, content := range tc.files {
				dotFile(t, root, name, content)
			}
			errs := Messages(ConfigureExternal(cfg, "web/apps/ui", nil))
			if tc.want == "" && len(errs) != 0 || tc.want != "" && (len(errs) != 1 || !strings.HasSuffix(errs[0], tc.want)) {
				t.Errorf("errors = %q, want one that names %q", errs, tc.want)
			}
			got, hint := ExternalLabels(cfg, "npm", "react")
			if len(got) != 0 {
				t.Errorf("labels = %v, want none", got)
			}
			if tc.want == "" && hint != "" || !strings.HasSuffix(hint, tc.want) {
				t.Errorf("hint = %q, want it to name %q", hint, tc.want)
			}
		})
	}
}

const testMavenModule = `maven = use_extension("@rules_jvm_external//:extensions.bzl", "maven")
`

func taggedConfig(t *testing.T, files map[string]string) *config.Config {
	t.Helper()
	cfg, root := externalConfig(t)
	for name, content := range files {
		dotFile(t, root, name, content)
	}
	t.Cleanup(Errors.Reset)
	Errors.Reset()
	if errs := ConfigureExternal(cfg, "", nil); errs != nil {
		t.Fatal(errs)
	}
	return cfg
}

func TestAKindThatTakesAnyHubGetsTheFirstThatLocksTheName(t *testing.T) {
	const lock = "packages:\n  lints:\n    dependency: \"direct dev\"\n    source: hosted\n    version: \"1.0.0\"\n"
	const module = `pub = use_extension("@rules_dx//dart:extensions.bzl", "pub")
pub.from_lock(name = "one", lock = "//a:pubspec.lock")
pub.from_lock(name = "two", lock = "//b:pubspec.lock")
use_repo(pub, "one", "two")
`
	cfg := taggedConfig(t, map[string]string{"MODULE.bazel": module, "a/pubspec.lock": lock, "b/pubspec.lock": lock})
	lang := NewSingleLang(SingleLangSpec{LanguageName: "dart", LibraryKind: "lib", ExtraKinds: []string{"options"}, External: "pub", AnyHubKinds: []string{"options"}})
	for kind, want := range map[string]string{"options": "@one//:lints", "lib": "@one//:lints,@two//:lints"} {
		spec := lang.ResolveSpecFor(cfg, rule.NewRule(kind, "x"), label.New("", "", "x"))
		if got, _ := spec.External("lints"); labelStrings(got) != want {
			t.Errorf("%s: labels = %q, want %q", kind, labelStrings(got), want)
		}
	}
}

func TestTaggedLockResolution(t *testing.T) {
	const guava = `{"packages": {"com.google.guava:guava": ["com.google.common.collect"]}}`
	const joda = `{"packages": {"joda-time:joda-time": ["org.joda.time"]}}`
	for _, tc := range []struct {
		name, module, directives, imp, want string
		files                               map[string]string
	}{
		{
			name:   "default hub name of the tag",
			module: testMavenModule + `maven.install(lock_file = "//deps:lock.json")` + "\nuse_repo(maven, \"maven\")\n",
			files:  map[string]string{"deps/lock.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@maven//:com_google_guava_guava",
		},
		{
			name:   "dictionary alias in another file",
			module: testMavenModule + `maven.install(name = "a.b", lock_file = "//deps:lock.json")` + "\ninclude(\"//deps:use.MODULE.bazel\")\n",
			files: map[string]string{
				"deps/lock.json":        guava,
				"deps/use.MODULE.bazel": testMavenModule + `use_repo(maven, **{"ab": "a.b"})` + "\n",
			},
			imp: "com.google.common.collect.Lists", want: "@ab//:com_google_guava_guava",
		},
		{
			name:   "lock at the package wins over one elsewhere",
			module: testMavenModule + `maven.install(name = "one", lock_file = "//app:one.json")` + "\n" + `maven.install(name = "two", lock_file = "//deps:two.json")` + "\nuse_repo(maven, \"one\", \"two\")\n",
			files:  map[string]string{"app/one.json": guava, "deps/two.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@one//:com_google_guava_guava",
		},
		{
			name:   "default hub wins over another hub",
			module: testMavenModule + `maven.install(lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "spark", lock_file = "//deps:two.json")` + "\nuse_repo(maven, \"maven\", \"spark\")\n",
			files:  map[string]string{"deps/one.json": guava, "deps/two.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@maven//:com_google_guava_guava",
		},
		{
			name:   "renamed default hub wins over another hub",
			module: testMavenModule + `maven.install(name = "aaa", lock_file = "//deps:two.json")` + "\n" + `maven.install(name = "maven", lock_file = "//deps:one.json")` + "\nuse_repo(maven, \"aaa\", jvm = \"maven\")\n",
			files:  map[string]string{"deps/one.json": guava, "deps/two.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@jvm//:com_google_guava_guava",
		},
		{
			name:   "hub renamed to the default name is not the default hub",
			module: testMavenModule + `maven.install(name = "one", lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "two", lock_file = "//deps:two.json")` + "\nuse_repo(maven, \"two\", maven = \"one\")\n",
			files:  map[string]string{"deps/one.json": guava, "deps/two.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@maven//:com_google_guava_guava,@two//:com_google_guava_guava",
		},
		{
			name:   "only another hub has the import",
			module: testMavenModule + `maven.install(lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "spark", lock_file = "//deps:two.json")` + "\nuse_repo(maven, \"maven\", \"spark\")\n",
			files:  map[string]string{"deps/one.json": guava, "deps/two.json": joda},
			imp:    "org.joda.time.DateTime", want: "@spark//:joda_time_joda_time",
		},
		{
			name:   "two other hubs have the import",
			module: testMavenModule + `maven.install(lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "spark", lock_file = "//deps:two.json")` + "\n" + `maven.install(name = "flink", lock_file = "//deps:three.json")` + "\nuse_repo(maven, \"flink\", \"maven\", \"spark\")\n",
			files:  map[string]string{"deps/one.json": guava, "deps/two.json": joda, "deps/three.json": joda},
			imp:    "org.joda.time.DateTime", want: "@spark//:joda_time_joda_time,@flink//:joda_time_joda_time",
		},
		{
			name:   "nearer lock wins over the default hub",
			module: testMavenModule + `maven.install(lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "spark", lock_file = "//app:two.json")` + "\nuse_repo(maven, \"maven\", \"spark\")\n",
			files:  map[string]string{"deps/one.json": guava, "app/two.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@spark//:com_google_guava_guava",
		},
		{
			name:   "nearest lock does not have the import",
			module: testMavenModule + `maven.install(lock_file = "//app:one.json")` + "\n" + `maven.install(name = "spark", lock_file = "//third_party:spark.json")` + "\nuse_repo(maven, \"maven\", \"spark\")\n",
			files:  map[string]string{"app/one.json": guava, "third_party/spark.json": joda},
			imp:    "org.joda.time.DateTime", want: "",
		},
		{
			name:   "tag through a second name of the extension",
			module: testMavenModule + "m = maven\n" + `m.install(name = "one", lock_file = "//deps:one.json")` + "\nuse_repo(m, uno = \"one\")\n",
			files:  map[string]string{"deps/one.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@uno//:com_google_guava_guava",
		},
		{
			name:   "tag in a list",
			module: testMavenModule + `[maven.install(name = "one", lock_file = "//deps:one.json") for _ in [1]]` + "\nuse_repo(maven, \"one\")\n",
			files:  map[string]string{"deps/one.json": guava},
			imp:    "com.google.common.collect.Lists", want: "@one//:com_google_guava_guava",
		},
		{
			name: "isolated extensions with the same hub name",
			module: `a = use_extension("@rules_jvm_external//:extensions.bzl", "maven", isolate = True)
b = use_extension("@rules_jvm_external//:extensions.bzl", "maven", isolate = True)
a.install(lock_file = "//deps:one.json")
b.install(lock_file = "//deps:two.json")
use_repo(a, a_maven = "maven")
use_repo(b, b_maven = "maven")
`,
			files: map[string]string{"deps/one.json": guava, "deps/two.json": joda},
			imp:   "org.joda.time.DateTime", want: "@b_maven//:joda_time_joda_time",
		},
		{
			name:       "directive without a repo takes the hub of the tag",
			module:     testMavenModule + `maven.install(name = "one", lock_file = "//deps:one.json")` + "\n" + `maven.install(name = "two", lock_file = "//deps:two.json")` + "\nuse_repo(maven, \"one\", \"two\")\n",
			files:      map[string]string{"deps/one.json": guava, "deps/two.json": guava},
			directives: "# gazelle:dx_external maven deps/two.json\n",
			imp:        "com.google.common.collect.Lists", want: "@two//:com_google_guava_guava",
		},
		{
			name:       "off leaves the tagged locks out",
			module:     testMavenModule + `maven.install(name = "one", lock_file = "//deps:one.json")` + "\nuse_repo(maven, \"one\")\n",
			files:      map[string]string{"deps/one.json": guava},
			directives: "# gazelle:dx_external maven off\n",
			imp:        "com.google.common.collect.Lists", want: "",
		},
		{
			name:   "lock of another repository",
			module: testMavenModule + `maven.install(name = "one", lock_file = "@other//deps:one.json")` + "\nuse_repo(maven, \"one\")\n",
			files:  map[string]string{"deps/one.json": guava},
			imp:    "com.google.common.collect.Lists", want: "",
		},
		{
			name:   "label through the own module name",
			module: "module(name = \"mine\", repo_name = \"me\")\n" + testMavenModule + `maven.install(name = "one", lock_file = "@me//deps:one.json")` + "\nuse_repo(maven, \"one\")\n",
			files:  map[string]string{"deps/one.json": joda},
			imp:    "org.joda.time.DateTime", want: "@one//:joda_time_joda_time",
		},
	} {
		t.Run(tc.name, func(t *testing.T) {
			tc.files["MODULE.bazel"] = tc.module
			cfg := taggedConfig(t, tc.files)
			app := cfg.Clone()
			if errs := ConfigureExternal(app, "app", directiveFile(t, "app", tc.directives)); errs != nil {
				t.Fatal(errs)
			}
			got, _ := ExternalLabels(app, "maven", tc.imp)
			if labelStrings(got) != tc.want {
				t.Errorf("labels = %q, want %q", labelStrings(got), tc.want)
			}
			if errs := Errors.Take(); errs != nil {
				t.Errorf("errors = %v", errs)
			}
		})
	}
}

func TestTaggedLockProblems(t *testing.T) {
	for _, tc := range []struct{ name, tag, want string }{
		{"computed lock", `maven.install(name = "one", lock_file = LOCK)`, "module: MODULE.bazel:2: cannot read lock_file of maven.install, which is not a string literal; write the string there"},
		{"computed hub", `maven.install(name = HUB, lock_file = "//:lock.json")`, "module: MODULE.bazel:2: cannot read name of maven.install, which is not a string literal; write the string there"},
		{"missing", `maven.install(name = "one", lock_file = "//:gone.json")`, "module: MODULE.bazel:2: maven.install names the lock gone.json, which does not exist"},
		{"directory", `maven.install(name = "one", lock_file = "//:dir")`, "module: MODULE.bazel:2: cannot read dir, the lock of maven.install: is a directory"},
		{"no lock", `maven.install(name = "one")`, ""},
		{"tags in a list comprehension", `[maven.install(name = n, lock_file = "//:%s.json" % n) for n in ["one", "two"]]`, "module: MODULE.bazel:2: cannot read lock_file of maven.install, which is not a string literal; write the string there"},
		{"extension in a loop variable", `[m.install(name = "one", lock_file = "//:one.json") for m in [maven]]`, "module: MODULE.bazel:2: cannot read this use of maven; write its tags as maven.<tag>(...)"},
		{"tag class in a variable", "install = maven.install\ninstall(name = \"one\", lock_file = \"//:one.json\")", "module: MODULE.bazel:2: cannot read this use of maven; write its tags as maven.<tag>(...)"},
		{"extension without a name", "use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\").install(name = \"one\", lock_file = \"//:one.json\")", "module: MODULE.bazel:2: cannot read this use of use_extension; write its tags as <name>.<tag>(...)"},
		{"computed extension file", "jvm = use_extension(FILE, \"maven\")\njvm.install(name = \"one\", lock_file = \"//:one.json\")", "module: MODULE.bazel:2: cannot read extension_bzl_file of use_extension, which is not a string literal; write the string there"},
		{"computed isolate", "jvm = use_extension(\"@rules_jvm_external//:extensions.bzl\", \"maven\", isolate = X)\njvm.install(name = \"one\", lock_file = \"//:one.json\")", "module: MODULE.bazel:2: cannot read isolate of use_extension, which is not True or False; write the value there"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{"MODULE.bazel": testMavenModule + tc.tag + "\n", "dir/file": ""})
			if got, _ := ExternalLabels(cfg, "maven", "org.junit.Test"); got != nil {
				t.Errorf("labels = %v", got)
			}
			if got := strings.Join(Messages(Errors.Take()), "|"); got != tc.want {
				t.Errorf("errors = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestDefaultHubWithoutUseRepoIsNotReplaced(t *testing.T) {
	const lock = `{"packages": {"joda-time:joda-time": ["org.joda.time"]}}`
	cfg := taggedConfig(t, map[string]string{
		"MODULE.bazel": testMavenModule + `maven.install(lock_file = "//deps:one.json")
maven.install(name = "spark", lock_file = "//deps:two.json")
use_repo(maven, "spark")
`,
		"deps/one.json": lock,
		"deps/two.json": lock,
	})
	got, hint := ExternalLabels(cfg, "maven", "org.joda.time.DateTime")
	want := `@maven provides it, but MODULE.bazel does not import that repository; add use_repo(maven, "maven") (deps/one.json)`
	if got != nil || hint != want {
		t.Errorf("got %v, hint %q, want hint %q", got, hint, want)
	}
}

func TestComputedUseRepo(t *testing.T) {
	for _, use := range []string{"use_repo(maven, HUB)", "use_repo(maven, one = HUB)", "use_repo(maven, **{\"x\": HUB})", "[use_repo(maven, n) for n in [\"one\"]]"} {
		t.Run(use, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{
				"MODULE.bazel":   testMavenModule + `maven.install(name = "one", lock_file = "//deps:lock.json")` + "\n" + use + "\n",
				"deps/lock.json": `{"packages": {"joda-time:joda-time": ["org.joda.time"]}}`,
			})
			got, hint := ExternalLabels(cfg, "maven", "org.joda.time.DateTime")
			want := "@one provides it, but the use_repo at MODULE.bazel:3 has names that are not string literals; write the strings there (deps/lock.json)"
			if got != nil || hint != want {
				t.Errorf("got %v, hint %q, want hint %q", got, hint, want)
			}
		})
	}
}

func TestUntaggedLockNextToTaggedOnes(t *testing.T) {
	cfg := taggedConfig(t, map[string]string{
		"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "tools", lock = "//tools:uv.lock")
use_repo(uv, "tools")
`,
		"tools/uv.lock": "version = 1\n\n[[package]]\nname = \"requests\"\nversion = \"1\"\n",
		"app/uv.lock":   "version = 1\n\n[[package]]\nname = \"requests\"\nversion = \"2\"\n",
	})
	const want = `module: app/uv.lock is not the lock of any tag in MODULE.bazel; name it in a tag, or choose a lock with "# gazelle:dx_external python <lock>" in app/BUILD.bazel`
	for _, tc := range []struct{ rel, directives, labels, problem string }{
		{"app", "", "", want},
		{"app/sub", "", "", want},
		{"app", "# gazelle:dx_external python tools/uv.lock\n", "@tools//requests", ""},
		{"tools", "", "@tools//requests", ""},
		{"other", "", "@tools//requests", ""},
	} {
		t.Run(tc.rel+tc.directives, func(t *testing.T) {
			at := cfg.Clone()
			if path.Dir(tc.rel) != "." {
				if errs := ConfigureExternal(at, path.Dir(tc.rel), nil); errs != nil {
					t.Fatal(errs)
				}
				at = at.Clone()
			}
			if errs := ConfigureExternal(at, tc.rel, directiveFile(t, tc.rel, tc.directives)); errs != nil {
				t.Fatal(errs)
			}
			got, _ := ExternalLabels(at, "python", "requests")
			if labelStrings(got) != tc.labels {
				t.Errorf("labels = %q, want %q", labelStrings(got), tc.labels)
			}
			if got := strings.Join(Messages(Errors.Take()), "|"); got != tc.problem {
				t.Errorf("errors = %q, want %q", got, tc.problem)
			}
		})
	}
}

func TestDirectiveWithoutRepoNeedsAHubName(t *testing.T) {
	const computed = "MODULE.bazel:2: cannot read name of maven.install, which is not a string literal; write the string there"
	for _, tc := range []struct{ name, tag, directive, want string }{
		{"computed hub", `maven.install(name = HUB, lock_file = "//:lock.json")`, "lock.json", "dx_external: //app: cannot tell the hub of lock.json: " + computed + "; or write the hub after the path in the dx_external line"},
		{"computed hub of another lock", `maven.install(name = HUB, lock_file = "//:other.json")` + "\n" + `maven.install(name = "one", lock_file = "//:lock.json")`, "lock.json", ""},
		{"no tag names the lock", `maven.install(name = "one", lock_file = "//:other.json")`, "lock.json", "dx_external: //app: cannot tell the hub of lock.json: name it in a tag in MODULE.bazel; or write the hub after the path in the dx_external line"},
		{"named in the line", `maven.install(name = HUB, lock_file = "//:lock.json")`, "lock.json one", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{"MODULE.bazel": testMavenModule + tc.tag + "\n", "lock.json": `{"packages": {}}`, "other.json": `{"packages": {}}`})
			errs := Messages(ConfigureExternal(cfg.Clone(), "app", directiveFile(t, "app", "# gazelle:dx_external maven "+tc.directive+"\n")))
			if got := strings.Join(errs, "|"); got != tc.want {
				t.Errorf("errors = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestExternalLabelsBesideNeedsTheSameLock(t *testing.T) {
	const pytest, both = "version = 1\n\n[[package]]\nname = \"pytest\"\nversion = \"1\"\n", "version = 1\n\n[[package]]\nname = \"pytest\"\nversion = \"1\"\n\n[[package]]\nname = \"coverage\"\nversion = \"1\"\n"
	for _, tc := range []struct{ name, a, b, want string }{
		{"both locks", both, both, "@py//coverage"},
		{"only one of the pytest locks", pytest, both, ""},
		{"only a lock without pytest", pytest, "version = 1\n\n[[package]]\nname = \"coverage\"\nversion = \"1\"\n", ""},
		{"next to a lock with neither", both, "version = 1\n", "@py//coverage"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{
				"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "py", lock = "//a:uv.lock")
uv.project(hub_name = "py", lock = "//b:uv.lock")
use_repo(uv, "py")
`,
				"a/uv.lock": tc.a,
				"b/uv.lock": tc.b,
			})
			if got := labelStrings(ExternalLabelsBeside(cfg, "python", "py", "pytest", "coverage")); got != tc.want {
				t.Errorf("labels = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestUVHubTakesSeveralLocks(t *testing.T) {
	cfg := taggedConfig(t, map[string]string{
		"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "py", lock = "//a:uv.lock")
uv.project(hub_name = "py", lock = "//b:uv.lock")
use_repo(uv, "py")
`,
		"a/uv.lock": "version = 1\n\n[[package]]\nname = \"attrs\"\nversion = \"1\"\n",
		"b/uv.lock": "version = 1\n\n[[package]]\nname = \"idna\"\nversion = \"1\"\n",
	})
	if got, _ := ExternalLabels(cfg, "python", "idna"); labelStrings(got) != "@py//idna" {
		t.Errorf("labels = %q", labelStrings(got))
	}
	if errs := Errors.Take(); errs != nil {
		t.Errorf("errors = %v", errs)
	}
}

func TestDefaultHubWithoutAReadableLock(t *testing.T) {
	const spark = `maven.install(name = "spark", lock_file = "//deps:spark.json")` + "\n"
	const suffix = `, so Gazelle cannot tell which hub to use; `
	for _, tc := range []struct{ name, tags, imp, labels, hint string }{
		{
			"no lock", `maven.install(artifacts = ["joda-time:joda-time:2.14.0"])`, "org.joda.time.DateTime", "",
			`@spark provides it, but the default hub "maven" (MODULE.bazel:2) has no lock` + suffix + `set lock_file in its maven.install tag`,
		},
		{
			"lock in another repository", `maven.install(lock_file = "@other//:lock.json")`, "org.joda.time.DateTime", "",
			`@spark provides it, but the lock of the default hub "maven" (MODULE.bazel:2) is in another repository` + suffix + `set lock_file in its maven.install tag to a file of this repository`,
		},
		{
			"only an artifact tag", `maven.artifact(group = "joda-time", artifact = "joda-time", version = "2.14.0")`, "org.joda.time.DateTime", "",
			`@spark provides it, but the default hub "maven" (MODULE.bazel:2) has no lock` + suffix + `set lock_file in its maven.install tag`,
		},
		{
			"computed hub without a lock", `maven.install(name = HUB)`, "org.joda.time.DateTime", "",
			`@spark provides it, but MODULE.bazel:2: cannot read name of maven.install, which is not a string literal; write the string there`,
		},
		{"import in no hub", `maven.install(artifacts = ["joda-time:joda-time:2.14.0"])`, "org.junit.Test", "", ""},
		{"another hub without a lock", `maven.install(name = "flink")`, "org.joda.time.DateTime", "@spark//:joda_time_joda_time", ""},
		{"lock in a second tag of the hub", "maven.install()\n" + `maven.install(lock_file = "//deps:maven.json")`, "org.joda.time.DateTime", "@spark//:joda_time_joda_time", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg := taggedConfig(t, map[string]string{
				"MODULE.bazel":    testMavenModule + tc.tags + "\n" + spark + "use_repo(maven, \"maven\", \"spark\")\n",
				"deps/spark.json": `{"packages": {"joda-time:joda-time": ["org.joda.time"]}}`,
				"deps/maven.json": `{"packages": {}}`,
			})
			got, hint := ExternalLabels(cfg, "maven", tc.imp)
			if labelStrings(got) != tc.labels || hint != tc.hint {
				t.Errorf("got %q, hint %q, want %q, hint %q", labelStrings(got), hint, tc.labels, tc.hint)
			}
			if errs := Errors.Take(); errs != nil {
				t.Errorf("errors = %v", errs)
			}
		})
	}
}

func TestNearestUVLockHidesOtherLocks(t *testing.T) {
	cfg := taggedConfig(t, map[string]string{
		"MODULE.bazel": `uv = use_extension("@rules_py//uv:extensions.bzl", "uv")
uv.project(hub_name = "py", lock = "//app:uv.lock")
uv.project(hub_name = "py", lock = "//b:uv.lock")
uv.project(hub_name = "tools", lock = "//tools:uv.lock")
use_repo(uv, "py", "tools")
`,
		"app/uv.lock":   "version = 1\n\n[[package]]\nname = \"attrs\"\nversion = \"1\"\n",
		"b/uv.lock":     "version = 1\n\n[[package]]\nname = \"idna\"\nversion = \"1\"\n",
		"tools/uv.lock": "version = 1\n\n[[package]]\nname = \"attrs\"\nversion = \"1\"\n\n[[package]]\nname = \"black\"\nversion = \"1\"\n",
	})
	app := cfg.Clone()
	if errs := ConfigureExternal(app, "app", nil); errs != nil {
		t.Fatal(errs)
	}
	for imp, want := range map[string]string{"attrs": "@py//attrs", "black": "", "idna": ""} {
		if got, _ := ExternalLabels(app, "python", imp); labelStrings(got) != want {
			t.Errorf("%s = %q, want %q", imp, labelStrings(got), want)
		}
	}
	for imp, want := range map[string]string{
		"black": "tools/uv.lock provides it, but this package uses app/uv.lock; add the dependency there",
		"idna":  "",
	} {
		if got := ExternalElsewhere(app, "python", imp); got != want {
			t.Errorf("hint for %s = %q, want %q", imp, got, want)
		}
	}
}

func TestUnresolvedHintKeepsTheLocksInUse(t *testing.T) {
	root := t.TempDir()
	dotFile(t, root, "app/maven_install.json", `{"packages": {"com.google.guava:guava": ["com.google.common.collect"]}}`)
	dotFile(t, root, "third_party/maven_install.json", `{"packages": {"com.google.guava:guava": ["com.google.common.collect"], "joda-time:joda-time": ["org.joda.time"]}}`)
	l := newExternalDotLang()
	l.Before(context.Background())
	cfg := resolveConfig(t, root, "")
	l.Configure(cfg, "", nil)
	l.Configure(cfg.Clone(), "third_party", nil)
	app := cfg.Clone()
	l.Configure(app, "app", nil)
	l.Resolve(app, resolverIndex(l), nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{"org.joda.time.DateTime"}), label.New("", "app", "app"))
	const want = `third_party/maven_install.json provides it, but this package uses app/maven_install.json; add the dependency there`
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, want) || strings.Contains(l.errors[0].Message, "# gazelle:dx_external") {
		t.Errorf("errors = %v, want one with %q", l.errors, want)
	}
}

func TestUnresolvedHintNamesTheLockWhenNoneIsInScope(t *testing.T) {
	const noLock = "no maven_install.json is in scope"
	const elsewhere = `third_party/maven_install.json provides it; add "# gazelle:dx_external maven third_party/maven_install.json maven" to BUILD.bazel`
	lock := `{"packages": {"com.google.guava:guava": ["com.google.common.collect"]}}`
	for _, tc := range []struct {
		name, lockAt, directives, imp, want, absent string
	}{
		{"no lock", "", "", "org.joda.time.DateTime", noLock, "provides it"},
		{"lock without the package", "maven_install.json", "", "org.joda.time.DateTime", "unresolved import", noLock},
		{"lock of another directory", "third_party/maven_install.json", "", "org.joda.time.DateTime", noLock, "provides it"},
		{"lock of another directory with the package", "third_party/maven_install.json", "", "com.google.common.collect.Lists", elsewhere, noLock},
		{"locks turned off", "", "# gazelle:dx_external maven off\n", "org.joda.time.DateTime", "unresolved import", noLock},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			if tc.lockAt != "" {
				dotFile(t, root, tc.lockAt, lock)
			}
			l := newExternalDotLang()
			l.Before(context.Background())
			cfg := resolveConfig(t, root, "")
			l.Configure(cfg, "", nil)
			l.Configure(cfg.Clone(), "third_party", nil)
			app := cfg.Clone()
			l.Configure(app, "app", directiveFile(t, "app", tc.directives))
			l.Resolve(app, resolverIndex(l), nil, rule.NewRule(dotKind, "app"), WrapImportSet([]string{tc.imp}), label.New("", "app", "app"))
			if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, tc.want) || strings.Contains(l.errors[0].Message, tc.absent) {
				t.Errorf("errors = %v, want one with %q and without %q", l.errors, tc.want, tc.absent)
			}
		})
	}
}

func TestEveryLockTagOfThisRepositoryIsRead(t *testing.T) {
	module, err := os.ReadFile(filepath.Join(os.Getenv("TEST_SRCDIR"), filepath.FromSlash(os.Getenv("MODULE_FILE"))))
	if err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	dotFile(t, root, "MODULE.bazel", string(module))
	for eco, parser := range externalParsers {
		if parser.Tag == nil {
			continue
		}
		read := map[string]bool{}
		for _, lock := range readHubLocks(root, *parser.Tag).locks {
			read[lock.path] = true
		}
		for _, tag := range ModuleTags(root) {
			lock, _ := tag.String(parser.Tag.Lock)
			file, local := tag.LocalFile(lock)
			if local && path.Base(file) == parser.Discover && !read[file] {
				t.Errorf("%s: %s.%s of %v names %s, which the %s reader leaves out", tag.Position(), tag.Proxy, tag.Class, tag.Extension, file, eco)
			}
		}
	}
}

func TestKotlinTestAnnotationOwners(t *testing.T) {
	for _, tc := range []struct {
		name, frameworks, imp string
		want                  []string
	}{
		{"Jupiter", `"k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.Test", []string{"org.junit.jupiter.api.Test"}},
		{"JUnit 4", `"k:junit": ["kotlin.test.junit"]`, "kotlin.test.BeforeTest", []string{"org.junit.Test"}},
		{"assertion", `"k:jupiter": ["kotlin.test.junit5"]`, "kotlin.test.assertEquals", nil},
		{"none", `"k:other": ["other"]`, "kotlin.test.Test", nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cfg, root := externalConfig(t)
			dotFile(t, root, "maven_install.json", `{"packages": {`+tc.frameworks+`}}`)
			if errs := ConfigureExternal(cfg, "", nil); errs != nil {
				t.Fatal(errs)
			}
			if got := KotlinTestAnnotationOwners(cfg, []string{tc.imp}); !slices.Equal(got, tc.want) {
				t.Errorf("owners = %v, want %v", got, tc.want)
			}
		})
	}
}
