package ownership

import (
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"unicode/utf16"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
)

func TestNames(t *testing.T) {
	for name, f := range map[string]func(string) bool{
		"CMakeLists.txt":  isCMake,
		"toolchain.cmake": isCMake,
		"main.bicep":      isBicep,
		"prod.bicepparam": isBicep,
		"guide.adoc":      isAsciiDoc,
		"guide.asciidoc":  isAsciiDoc,
		"guide.rst":       isRst,
		"guide.rest":      isRst,
		"query.sql":       isSQL,
	} {
		if !f(name) {
			t.Errorf("%s should match", name)
		}
	}
	for name, f := range map[string]func(string) bool{
		"cmakelists.txt":  isCMake,
		"main.bicep.json": isBicep,
		"key.asc":         isAsciiDoc,
		"guide.rst.txt":   isRst,
		"query.sql.gz":    isSQL,
	} {
		if f(name) {
			t.Errorf("%s should not match", name)
		}
	}
}

func TestLeftoverNames(t *testing.T) {
	for name, want := range map[string]bool{
		"index.html":       true,
		"page.html.jinja":  true,
		"page.htm.j2":      true,
		"page.html.tmpl":   true,
		"page.gohtml":      true,
		"list.hbs":         true,
		"nginx.conf.j2":    false,
		"deploy.yaml.tmpl": false,
		"base.jinja":       false,
	} {
		if got := isHTMLTemplate(name); got != want {
			t.Errorf("isHTMLTemplate(%q) = %v, want %v", name, got, want)
		}
	}
	for _, tc := range []struct {
		class, name string
		want        bool
	}{
		{"json", "tsconfig.json", true},
		{"json", "settings.jsonc", true},
		{"json", "app.json5", true},
		{"json", ".json", false},
		{"elixir", "mix.exs", true},
		{"elixir", ".formatter.exs", true},
		{"elixir", "app.ex", true},
		{"elixir", "page.eex", false},
		{"powershell", "Settings.psd1", true},
		{"powershell", "run.ps1", true},
		{"css", "site.css", true},
		{"css", "theme.scss", true},
		{"css", "old.less", true},
		{"css", "indented.sass", false},
		{"graphql", "schema.graphql", true},
		{"graphql", "query.gql", true},
		{"html", "index.html", true},
		{"html", "index.htm", true},
		{"html", "page.html.j2", false},
		{"go_module", "go.mod", true},
		{"go_module", "go.work", true},
		{"go_module", "go.sum", false},
		{"starlark", "BUILD", true},
		{"starlark", "defs.bzl", true},
		{"markdown", "README.md", true},
		{"toml", "Cargo.toml", true},
		{"shell", "run.sh", true},
		{"shell", "run", false},
	} {
		if got := isLeftover(tc.class)(tc.name); got != tc.want {
			t.Errorf("%s %q = %v, want %v", tc.class, tc.name, got, tc.want)
		}
	}
}

func TestDockerfileNames(t *testing.T) {
	for _, name := range []string{
		"Dockerfile",
		"Containerfile",
		"Dockerfile.dev",
		"Dockerfile.go",
		"Dockerfile.prebuilt",
		"Containerfile.ci",
		"app.Dockerfile",
		"app.dockerfile",
		"app.Containerfile",
		"app.containerfile",
	} {
		if !isDockerfile(name) {
			t.Errorf("%s should match", name)
		}
	}
	for _, name := range []string{
		"Dockerfile.dockerignore",
		"app.dockerignore",
		".dockerignore",
		"Dockerfile-dev",
		"dockerfile",
		"Dockerfile.",
		".Dockerfile",
		"Dockerfiles",
		"README.md",
		"dockerfile.md",
		"containerfile.md",
		"dockerfile_notes.md",
		"app.DOCKERFILE",
	} {
		if isDockerfile(name) {
			t.Errorf("%s should not match", name)
		}
	}
}

func TestYAMLSniff(t *testing.T) {
	for _, c := range []struct {
		head string
		f    func([]byte) bool
		want bool
	}{
		{"AWSTemplateFormatVersion: \"2010-09-09\"\n", isCloudFormation, true},
		{"# c\nResources:\n  B:\n", isCloudFormation, true},
		{"  Resources:\n", isCloudFormation, false},
		{"key: value\n", isCloudFormation, false},
		{"{\"Resources\": {}}\n", isCloudFormation, false},
		{"{\"AWSTemplateFormatVersion\": \"2010-09-09\"}", isCloudFormationJSON, true},
		{"\ufeff {\"Resources\": {\"B\": {\"Type\": \"AWS::S3::Bucket\"}}}", isCloudFormationJSON, true},
		{"{\"Resources\": {\"B\": {\"Type\": \"file\"}}}", isCloudFormationJSON, false},
		{"{\"nested\": {\"AWSTemplateFormatVersion\": 1}}", isCloudFormationJSON, false},
		{"AWSTemplateFormatVersion: x\n", isCloudFormationJSON, false},
		{"openapi: 3.1.0\n", isAPISpec, true},
		{"swagger: \"2.0\"\n", isAPISpec, true},
		{"{\n  \"openapi\": \"3.0.3\"\n}", isAPISpec, true},
		{"{\"swagger\": \"2.0\"}", isAPISpec, true},
		{"{\"info\": {\"openapi\": \"3.0.3\"}}", isAPISpec, false},
		{strings.Repeat("# x\n", sniffBytes) + "openapi: 3.1.0\n", isAPISpec, false},
	} {
		if got := c.f([]byte(c.head)); got != c.want {
			t.Errorf("%q: got %v, want %v", c.head, got, c.want)
		}
	}
}

func TestDependencySetStale(t *testing.T) {
	set := rule.NewRule(dependencySetKind, "web")
	if !dependencySetStale(set, true) {
		t.Error("a set target absent from the dependency sets should be stale")
	}
	if dependencySetStale(set, false) {
		t.Error("without the dependency sets no set target should be stale")
	}
	if dependencySetStale(rule.NewRule("sh_binary", "web"), true) {
		t.Error("another kind should not be stale")
	}
}

func TestDependencySetRulesOwner(t *testing.T) {
	root := t.TempDir()
	for _, dir := range []string{"", "php", "jvm", "phpx"} {
		if err := os.MkdirAll(filepath.Join(root, dir), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(root, dir, "BUILD.bazel"), nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	c := &config.Config{RepoRoot: root, ValidBuildFileNames: []string{"BUILD.bazel"}}
	sets := []dependencySet{
		{Dir: "php", Name: "web"},
		{Dir: "jvm/scala3", Name: "scala3"},
		{Dir: ".", Name: "hackage"},
	}
	for _, tc := range []struct{ rel, want string }{
		{"", "hackage"},
		{"php", "web"},
		{"jvm", "scala3"},
		{"phpx", ""},
		{"jvm/scala3", ""},
	} {
		var got []string
		for _, r := range dependencySetRules(language.GenerateArgs{Config: c, Rel: tc.rel}, sets) {
			got = append(got, r.Name())
		}
		if joined := strings.Join(got, ","); joined != tc.want {
			t.Errorf("%q: got %q, want %q", tc.rel, joined, tc.want)
		}
	}
}

const testMsixManifest = `<Package><Identity Name="Demo" Publisher="CN=Demo" Version="1.0.0.0"/><Properties><Logo>logo.png</Logo></Properties></Package>`

func msixArgs(t *testing.T, manifest string) language.GenerateArgs {
	t.Helper()
	args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/" + msixManifest: manifest}, []string{"LICENSE", msixManifest, "logo.png"})
	args.OtherGen = []*rule.Rule{rule.NewRule("rust_binary", "demo")}
	return args
}

func msixPackages(rules []*rule.Rule) []*rule.Rule {
	return slices.DeleteFunc(slices.Clone(rules), func(r *rule.Rule) bool { return r.Kind() != msixKind })
}

func TestGenerateReportsAnUnreadableMsixManifest(t *testing.T) {
	fixture.CheckReads(t, NewLanguage, "pkg/demo/"+msixManifest, func(t *testing.T) language.GenerateArgs {
		return msixArgs(t, testMsixManifest)
	})
}

func TestGenerateSkipsADirectoryNamedLikeASource(t *testing.T) {
	lang := NewLanguage()
	result := fixture.Generate(t, lang, map[string]string{"pkg/demo/conf.yaml/file": ""}, []string{"conf.yaml"})
	if len(result.Gen) != 0 {
		t.Errorf("generated %d rules, want none", len(result.Gen))
	}
	fixture.WantRefusals(t, lang, nil)
}

func TestLeftoversComeFromSourceFoldersOnly(t *testing.T) {
	for folder, want := range map[string]bool{"sub": true, ".github": true, ".hidden": false, "node_modules": false, "sub/node_modules": false} {
		t.Run(folder, func(t *testing.T) {
			note := folder + "/notes.md"
			args := fixture.Args(t, "pkg", map[string]string{"pkg/BUILD.bazel": "", "pkg/" + note: "# Notes\n"}, nil)
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, nil)
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			got := slices.ContainsFunc(fixture.GenerateAndFinish(NewLanguage(), args).Gen, func(r *rule.Rule) bool {
				return slices.Contains(r.AttrStrings("srcs"), note)
			})
			if got != want {
				t.Errorf("listed %s = %v, want %v", note, got, want)
			}
		})
	}
}

func pageArgs(t *testing.T, page, build string) language.GenerateArgs {
	t.Helper()
	args := fixture.Args(t, "pkg/demo", map[string]string{"pkg/demo/BUILD.bazel": build, "pkg/demo/index.html": page}, []string{"BUILD.bazel", "index.html"})
	file, err := rule.LoadFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
	if err != nil {
		t.Fatal(err)
	}
	args.File = file
	return args
}

func TestAPageIsATemplateWhenAnyPartOfItHasATemplateTag(t *testing.T) {
	filler := strings.Repeat("<p>text</p>\n", sniffBytes)
	for _, tc := range []struct{ name, page, want string }{
		{"empty", "", "html_files"},
		{"no tag", filler, "html_files"},
		{"braces of a script", "<script>if (a) { b = {} }</script>", "html_files"},
		{"expression at the end", filler + "{{ title }}", "html_template_files"},
		{"statement at the end", filler + "{% endif %}", "html_template_files"},
		{"server tag at the end", filler + "<%= title %>", "html_template_files"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var owners []string
			for _, r := range fixture.GenerateAndFinish(NewLanguage(), pageArgs(t, tc.page, "")).Gen {
				if slices.Contains(r.AttrStrings("srcs"), "index.html") {
					owners = append(owners, r.Name())
				}
			}
			if !slices.Equal(owners, []string{tc.want}) {
				t.Errorf("listed in %q, want only %s", owners, tc.want)
			}
		})
	}
}

func TestGenerateReportsAnUnreadableListedPage(t *testing.T) {
	args := pageArgs(t, "", `html_library(name = "html_files", srcs = ["index.html"])`)
	fixture.ReplaceWithDirectory(t, filepath.Join(args.Dir, "index.html"))
	lang := NewLanguage()
	fixture.GenerateAndFinish(lang, args)
	fixture.WantRefusals(t, lang, []string{"ownership: pkg/demo: read index.html: "})
}

func ignoringArgs(t *testing.T, file, text string) language.GenerateArgs {
	t.Helper()
	args := fixture.Args(t, "", map[string]string{file: text, "BUILD.bazel": "", "ignored/notes.md": "", "kept/notes.md": ""}, []string{"BUILD.bazel"})
	loaded, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), "", nil)
	if err != nil {
		t.Fatal(err)
	}
	args.File = loaded
	return args
}

func TestGenerateReportsAnUnreadableIgnoreFile(t *testing.T) {
	for file, text := range map[string]string{
		".bazelignore": "ignored\n",
		"REPO.bazel":   "ignore_directories([\"ignored\"])\n",
	} {
		t.Run(file, func(t *testing.T) {
			fixture.CheckReads(t, NewLanguage, file, func(t *testing.T) language.GenerateArgs {
				return ignoringArgs(t, file, text)
			})
		})
	}
}

func TestGenerateReportsAComputedIgnoreList(t *testing.T) {
	for _, text := range []string{
		"ignore_directories(DIRS)\n",
		"ignore_directories([\"a\", B])\n",
		"ignore_directories([\n",
	} {
		lang := NewLanguage()
		fixture.GenerateAndFinish(lang, ignoringArgs(t, "REPO.bazel", text))
		fixture.WantRefusals(t, lang, []string{": read REPO.bazel: "})
	}
}

func TestTheBuildFileIsListedLikeOtherFiles(t *testing.T) {
	for _, tc := range []struct {
		name, ignore string
		linked       bool
		want         []string
	}{
		{"plain", "", false, []string{"BUILD.bazel", "defs.bzl"}},
		{"ignored by git", "BUILD.bazel\n", false, []string{"defs.bzl"}},
		{"link", "", true, []string{"defs.bzl"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{".gitignore": tc.ignore, "pkg/defs.bzl": "", "shared/BUILD.bazel": ""}
			if !tc.linked {
				files["pkg/BUILD.bazel"] = ""
			}
			args := fixture.Args(t, "pkg", files, []string{"BUILD.bazel", "defs.bzl"})
			if tc.linked {
				build := filepath.Join(args.Dir, "BUILD.bazel")
				linktest.Link(t, filepath.Join("..", "shared", "BUILD.bazel"), build)
				info, err := os.Lstat(build)
				if err != nil {
					t.Fatal(err)
				}
				if info.Mode().IsRegular() {
					tc.want = []string{"BUILD.bazel", "defs.bzl"}
				}
			}
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, nil)
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			var got []string
			for _, r := range fixture.GenerateAndFinish(NewLanguage(), args).Gen {
				if r.Name() == "starlark_files" {
					got = r.AttrStrings("srcs")
				}
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("starlark_files lists %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateRefusesAListedSourceThatIsNotAFile(t *testing.T) {
	const directory, missing = "charts", "missing"
	for _, tc := range []struct {
		name, build, file, target string
		refused                   bool
	}{
		{"link to a directory", `kubernetes_library(name = "kubernetes", srcs = ["conf.yaml"])`, "conf.yaml", directory, true},
		{"dangling link", `kubernetes_library(name = "kubernetes", srcs = ["conf.yaml"])`, "conf.yaml", missing, true},
		{"next to another source", `kubernetes_library(name = "kubernetes", srcs = ["conf.yaml", "pod.yaml"])`, "conf.yaml", directory, true},
		{"own label", `kubernetes_library(name = "kubernetes", srcs = [":conf.yaml"])`, "conf.yaml", directory, true},
		{"own full label", `kubernetes_library(name = "kubernetes", srcs = ["//pkg/demo:conf.yaml"])`, "conf.yaml", directory, true},
		{"rule with its own name", `kubernetes_library(name = "config", srcs = ["conf.yaml"])`, "conf.yaml", directory, true},
		{"select", `kubernetes_library(name = "kubernetes", srcs = select({"//conditions:default": ["conf.yaml"]}))`, "conf.yaml", directory, true},
		{"generated file", `genrule(name = "gen", outs = ["conf.yaml"], cmd = "")
kubernetes_library(name = "kubernetes", srcs = ["conf.yaml"])`, "conf.yaml", missing, false},
		{"own label of a missing file", `kubernetes_library(name = "kubernetes", srcs = [":conf.yaml"])`, "conf.yaml", missing, false},
		{"target", `genrule(name = "conf.yaml", cmd = "")
kubernetes_library(name = "kubernetes", srcs = [":conf.yaml"])`, "conf.yaml", directory, false},
		{"label in another package", `kubernetes_library(name = "kubernetes", srcs = ["//other:conf.yaml"])`, "conf.yaml", directory, false},
		{"glob", `kubernetes_library(name = "kubernetes", srcs = glob(["*.yaml"]))`, "conf.yaml", directory, false},
		{"another kind", `filegroup(name = "config", srcs = ["conf.yaml"])`, "conf.yaml", directory, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "pkg/demo", map[string]string{
				"pkg/demo/BUILD.bazel":         tc.build,
				"pkg/demo/pod.yaml":            "apiVersion: v1\nkind: Pod\n",
				"pkg/demo/" + directory + "/a": "",
			}, []string{tc.file, "pod.yaml"})
			linktest.Link(t, tc.target, filepath.Join(args.Dir, tc.file))
			file, err := rule.LoadFile(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel)
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang := NewLanguage()
			result := lang.GenerateRules(args)
			var want []string
			if tc.refused {
				want = []string{"ownership: pkg/demo: read " + tc.file + ": "}
			} else if len(result.Empty) != 0 {
				t.Errorf("removed %d rules, want none", len(result.Empty))
			}
			fixture.WantRefusals(t, lang, want)
		})
	}
}

func utf16Text(text string, unit func(uint16) []byte) string {
	var out strings.Builder
	for _, u := range utf16.Encode([]rune("\ufeff" + text)) {
		out.Write(unit(u))
	}
	return out.String()
}

func TestGenerateDecodesTheMsixManifest(t *testing.T) {
	manifest := func(encoding, name string) string {
		return `<?xml version="1.0" encoding="` + encoding + `"?><Package><Identity Name="Demo" Publisher="CN=` + name + `" Version="1.0.0.0"/><Properties><Logo>logo.png</Logo></Properties></Package>`
	}
	for _, tc := range []struct{ name, content string }{
		{"UTF-8", manifest("utf-8", "Søren")},
		{"UTF-8 with a BOM", "\ufeff" + manifest("utf-8", "Søren")},
		{"UTF-16 little endian", utf16Text(manifest("utf-16", "Søren"), func(u uint16) []byte { return []byte{byte(u), byte(u >> 8)} })},
		{"UTF-16 big endian", utf16Text(manifest("utf-16", "Søren"), func(u uint16) []byte { return []byte{byte(u >> 8), byte(u)} })},
		{"windows-1252", manifest("windows-1252", "S\xf8ren")},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			result := fixture.GenerateAndFinish(lang, msixArgs(t, tc.content))
			fixture.WantRefusals(t, lang, nil)
			packages := msixPackages(result.Gen)
			if len(packages) != 1 || packages[0].AttrString("publisher") != "CN=Søren" {
				t.Fatalf("generated %+v, want one %s published by CN=Søren", result.Gen, msixKind)
			}
		})
	}
}

func TestHandwrittenMsixPackage(t *testing.T) {
	const handwritten = "msix_package(name = \"installer\", binary = \":demo\", identity_name = \"Demo\")\n"
	const generated = "msix_package(name = \"demo_msix\", binary = \":demo\", identity_name = \"Demo\")\n"
	const malformed = "<Package>"
	refusal := []string{"parse " + msixManifest + ": "}
	for _, tc := range []struct {
		name, build, manifest string
		want                  string
		refusals              []string
	}{
		{"none", "", testMsixManifest, "demo_msix", nil},
		{"handwritten", handwritten, testMsixManifest, "", nil},
		{"handwritten beside a malformed manifest", handwritten, malformed, "", nil},
		{"generated", generated, testMsixManifest, "demo_msix", nil},
		{"both", handwritten + generated, testMsixManifest, "demo_msix", nil},
		{"generated beside a malformed manifest", generated, malformed, "", refusal},
		{"both beside a malformed manifest", handwritten + generated, malformed, "", refusal},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := msixArgs(t, tc.manifest)
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte(tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang := NewLanguage()
			var names []string
			for _, r := range msixPackages(fixture.GenerateAndFinish(lang, args).Gen) {
				names = append(names, r.Name())
			}
			if got := strings.Join(names, " "); got != tc.want {
				t.Errorf("generated %q, want %q", got, tc.want)
			}
			fixture.WantRefusals(t, lang, tc.refusals)
		})
	}
}

func TestAFolderWhoseFileTheModuleNamesBecomesAPackage(t *testing.T) {
	for _, tc := range []struct{ name, label, want string }{
		{"named in its own folder", "//svc:go.work", "go_module_files starlark_files"},
		{"named from the root package", "//:svc/go.work", ""},
		{"of another repository", "@other//svc:go.work", ""},
		{"gone", "//svc:go.mod", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			args := fixture.Args(t, "svc", map[string]string{
				"MODULE.bazel": "go_deps = use_extension(\"@gazelle//:extensions.bzl\", \"go_deps\")\ngo_deps.from_file(go_work = \"" + tc.label + "\")\n",
				"svc/go.work":  "go 1.25\n",
			}, []string{"go.work"})
			lang := NewLanguage()
			var names []string
			for _, r := range fixture.GenerateAndFinish(lang, args).Gen {
				names = append(names, r.Name())
			}
			fixture.WantRefusals(t, lang, nil)
			if got := strings.Join(names, " "); got != tc.want {
				t.Errorf("generated %q, want %q", got, tc.want)
			}
		})
	}
}

func TestPackagesGoWithTheirFiles(t *testing.T) {
	const generated = `appimage_package(name = "app_appimage", app_name = "app", binary = ":demo", desktop = "app.desktop", icon = "app.svg", notice = ["LICENSE"], version = "1.0")
msix_package(name = "demo_msix", binary = ":demo", identity_name = "Demo", logo = "logo.png", notice = ["LICENSE"], publisher = "CN=Demo", version = "1.0.0.0")
`
	changed := strings.NewReplacer(`version = "1.0")`, `version = "2.0")`, `logo = "logo.png"`, `tags = ["mine"], logo = "logo.png"`).Replace(generated)
	tagged := strings.ReplaceAll(generated, `binary = `, `tags = ["mine"], binary = `)
	commented := strings.NewReplacer("appimage_package(", "# ours\nappimage_package(", "msix_package(", "# ours\nmsix_package(").Replace(generated)
	own := strings.NewReplacer(`identity_name = "Demo"`, `identity_name = "Mine"`, `icon = "app.svg"`, `icon = "mine.svg"`).Replace(generated)
	files := []string{"LICENSE", msixManifest, "app.desktop", "app.svg", "logo.png"}
	for _, tc := range []struct{ name, build, gone, want string }{
		{"notice", generated, "LICENSE", "app_appimage demo_msix"},
		{"icon", generated, "app.svg", "app_appimage"},
		{"desktop file", generated, "app.desktop", "app_appimage"},
		{"manifest", generated, msixManifest, "demo_msix"},
		{"desktop file of a changed package", tagged, "app.desktop", ""},
		{"manifest of a changed package", tagged, msixManifest, ""},
		{"desktop file of a commented package", commented, "app.desktop", ""},
		{"notice of changed packages", changed, "LICENSE", ""},
		{"icon of a changed package", changed, "app.svg", ""},
		{"notice of commented packages", commented, "LICENSE", ""},
		{"notice of packages with values of their own", own, "LICENSE", ""},
		{"notice beside two binaries", generated + "go_binary(name = \"other\")\n", "LICENSE", ""},
		{"icon beside two binaries", generated + "go_binary(name = \"other\")\n", "app.svg", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			present := map[string]string{}
			var regular []string
			for _, name := range files {
				if name != tc.gone {
					present["pkg/demo/"+name] = ""
					regular = append(regular, name)
				}
			}
			if tc.gone != msixManifest {
				present["pkg/demo/"+msixManifest] = testMsixManifest
			}
			args := fixture.Args(t, "pkg/demo", present, regular)
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, []byte("go_binary(name = \"demo\")\n"+tc.build))
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			lang := NewLanguage()
			var names []string
			for _, r := range fixture.GenerateAndFinish(lang, args).Empty {
				names = append(names, r.Name())
			}
			fixture.WantRefusals(t, lang, nil)
			if got := strings.Join(names, " "); got != tc.want {
				t.Errorf("removed %q, want %q", got, tc.want)
			}
		})
	}
}

func TestGenerateReportsAMalformedMsixManifest(t *testing.T) {
	for _, tc := range []struct{ name, content, problem string }{
		{"unclosed", "<Package>", ""},
		{"UTF-8 declared as UTF-16", `<?xml version="1.0" encoding="utf-16"?><Package/>`, `xml: opening charset "utf-16": the content is not UTF-16`},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := NewLanguage()
			fixture.GenerateAndFinish(lang, msixArgs(t, tc.content))
			fixture.WantRefusal(t, fixture.Refusal(t, lang), "ownership: pkg/demo: parse "+msixManifest+": "+tc.problem)
		})
	}
}

func TestPagesBuiltIntoASiteNameTheirBuilder(t *testing.T) {
	for _, tc := range []struct {
		name, pkg, page string
		files           map[string]string
		want            string
	}{
		{"MyST page", "docs", "index.md", map[string]string{"docs/conf.py": "extensions = [\"myst_parser\"]\n"}, "sphinx"},
		{"page below a Sphinx folder", "docs/guide", "index.md", map[string]string{"docs/conf.py": "extensions = [\"myst_nb\"]\n"}, "sphinx"},
		{"Sphinx without Markdown", "docs", "index.md", map[string]string{"docs/conf.py": "extensions = []\n"}, ""},
		{"page outside Sphinx", "docs", "index.md", nil, ""},
		{"Javadoc overview", "src/main/javadoc", "overview.html", nil, "javadoc"},
		{"other HTML page", "docs", "overview.html", nil, ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			files := map[string]string{tc.pkg + "/" + tc.page: "# Title\n"}
			maps.Copy(files, tc.files)
			files[tc.pkg+"/BUILD.bazel"] = ""
			args := fixture.Args(t, tc.pkg, files, []string{"BUILD.bazel", tc.page})
			file, err := rule.LoadData(filepath.Join(args.Dir, "BUILD.bazel"), args.Rel, nil)
			if err != nil {
				t.Fatal(err)
			}
			args.File = file
			var got []string
			for _, r := range fixture.GenerateAndFinish(NewLanguage(), args).Gen {
				if slices.Contains(r.AttrStrings("srcs"), tc.page) {
					got = append(got, r.AttrString("site_builder"))
				}
			}
			if !slices.Equal(got, []string{tc.want}) {
				t.Errorf("site_builder = %q, want %q", got, tc.want)
			}
		})
	}
}
