package powershell

import (
	"context"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"unicode/utf16"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/resolve"
)

func generateArgs(t *testing.T, lang language.Language, rel string, file *rule.File, files map[string]string) language.GenerateResult {
	t.Helper()
	return generateWith(t, true, lang, rel, file, files)
}

func generateWith(t *testing.T, fixtureTestonly bool, lang language.Language, rel string, file *rule.File, files map[string]string) language.GenerateResult {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, filepath.FromSlash(rel))
	regular := treetest.Write(t, dir, files)
	c := &config.Config{RepoRoot: root}
	common.SetFixtureTestonly(c, fixtureTestonly)
	return lang.GenerateRules(language.GenerateArgs{
		Config:       c,
		Dir:          dir,
		Rel:          rel,
		File:         file,
		RegularFiles: regular,
	})
}

func buildFile(t *testing.T, content string) *rule.File {
	t.Helper()
	f, err := rule.LoadData("pkg/greet/BUILD.bazel", "pkg/greet", []byte(content))
	if err != nil {
		t.Fatal(err)
	}
	return f
}

var greetPackage = map[string]string{
	"Greet.psd1":                  "@{\n  RootModule = 'Greet.psm1'\n  RequiredModules = @('Microsoft.PowerShell.Utility', 'Greet')\n}\n",
	"Greet.psm1":                  "Import-Module Shared\nfunction Get-Greeting { 'hi' }\n",
	"Greet.Tests.ps1":             "Import-Module (Join-Path $PSScriptRoot 'Greet.psm1')\nImport-Module Pester\n",
	"Hello.ps1":                   "Import-Module Greet\n",
	"PSGallery.requirements.psd1": "@{ Pester = '5.7.1' }\n",
}

func names(result language.GenerateResult) string {
	var out []string
	for _, r := range result.Gen {
		out = append(out, r.Kind()+":"+r.Name()+":"+strings.Join(r.AttrStrings("srcs"), "+"))
	}
	return strings.Join(out, ",")
}

func TestGenerateLibraryAndTests(t *testing.T) {
	lang := NewLanguage()
	result := generateArgs(t, lang, "pkg/greet", nil, greetPackage)
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	if got, want := names(result), "powershell_library:greet:Greet.psd1+Greet.psm1,powershell_test:greet_test:Greet.Tests.ps1"; got != want {
		t.Fatalf("rules = %s, want %s", got, want)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "Microsoft.PowerShell.Utility,Shared" {
		t.Errorf("library imports = %v; want own modules dropped", got)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[1]).Names; strings.Join(got, ",") != "Greet,Pester" {
		t.Errorf("test imports = %v", got)
	}
	if result.Gen[0].Attr("testonly") != nil {
		t.Error("library outside fixtures is testonly")
	}
}

func TestGenerateLibraryShipsDotSourcedHelpers(t *testing.T) {
	files := map[string]string{
		"Greet.psm1":      ". \"$PSScriptRoot/Private.ps1\"\nfunction Get-Greeting { Format-Greeting }\n",
		"Private.ps1":     ". (Join-Path $PSScriptRoot 'Format.ps1')\nImport-Module Shared\n",
		"Format.ps1":      "Import-Module Greet\n. $PSScriptRoot/Missing.ps1\n. $PSScriptRoot/Greet.Tests.ps1\nfunction Format-Greeting { 'hi' }\n",
		"Hello.ps1":       "Import-Module Greet\n",
		"Greet.Tests.ps1": "Import-Module Greet\n",
	}
	lang := NewLanguage()
	result := generateArgs(t, lang, "pkg/greet", nil, files)
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	if got, want := names(result), "powershell_library:greet:Format.ps1+Greet.psm1+Private.ps1,powershell_test:greet_test:Greet.Tests.ps1"; got != want {
		t.Fatalf("rules = %s, want %s", got, want)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "Shared" {
		t.Errorf("library imports = %v; want the helpers' imports without the library's own module", got)
	}
}

func TestGenerateFollowsSymlinksInADotSourcedFolder(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "greet")
	regular := treetest.Write(t, dir, map[string]string{
		"Greet.psm1":        "Get-ChildItem $PSScriptRoot/Public/*.ps1 | ForEach-Object { . $_ }\n",
		"BUILD.bazel":       "",
		"shared/Linked.ps1": "function Get-Linked { 'hi' }\n",
		"Public/Plain.ps1":  "function Get-Plain { 'hi' }\n",
		"Root.ps1":          "function Get-Root { 'hi' }\n",
	})
	if err := os.Symlink(filepath.Join(dir, "shared", "Linked.ps1"), filepath.Join(dir, "Public", "Linked.ps1")); err != nil {
		t.Fatal(err)
	}
	c := &config.Config{RepoRoot: root}
	lang := NewLanguage()
	result := lang.GenerateRules(language.GenerateArgs{Config: c, Dir: dir, Rel: "pkg/greet", RegularFiles: regular})
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	if got, want := names(result), "powershell_library:greet:Greet.psm1+Public/Linked.ps1+Public/Plain.ps1"; got != want {
		t.Fatalf("rules = %s, want %s", got, want)
	}
}

func TestGenerateFailsOnADotSourcedFolderItCannotRead(t *testing.T) {
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "greet")
	regular := treetest.Write(t, dir, map[string]string{
		"Greet.psm1": "Get-ChildItem $PSScriptRoot/Public/*.ps1 | ForEach-Object { . $_ }\n",
	})
	loop := filepath.Join(dir, "Public")
	if err := os.Symlink(loop, loop); err != nil {
		t.Fatal(err)
	}
	lang := NewLanguage()
	lang.GenerateRules(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: dir, Rel: "pkg/greet", RegularFiles: regular})
	if !common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation passed without the folder's scripts")
	}
}

func TestGenerateFixtureLibraryIsTestonly(t *testing.T) {
	result := generateArgs(t, NewLanguage(), "tests/fixtures/greet", nil, greetPackage)
	if !result.Gen[0].AttrBool("testonly") || result.Gen[1].Attr("testonly") != nil {
		t.Errorf("testonly = %v / %v, want library only", result.Gen[0].AttrBool("testonly"), result.Gen[1].Attr("testonly"))
	}
}

func TestGenerateFixtureLibraryWithoutDirectiveIsNotTestonly(t *testing.T) {
	result := generateWith(t, false, NewLanguage(), "tests/fixtures/greet", nil, greetPackage)
	if result.Gen[0].Attr("testonly") != nil {
		t.Error("fixture library is testonly without # gazelle:dx_fixture_testonly")
	}
}

func TestGenerateKeepsHandwrittenRules(t *testing.T) {
	file := buildFile(t, `powershell_library(name = "stale", srcs = ["Old.psm1"])

powershell_test(name = "old_test", srcs = ["Old.Tests.ps1"])

powershell_test(name = "pack_test", srcs = ["pack_test.ps1"])

powershell_binary(name = "hello", srcs = ["Hello.ps1"])

powershell_library(name = "mixed", srcs = ["Greet.psm1", "helpers.ps1"])
`)
	lang := NewLanguage()
	result := generateArgs(t, lang, "pkg/greet", file, greetPackage)
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	var empty []string
	for _, r := range result.Empty {
		empty = append(empty, r.Kind()+":"+r.Name())
	}
	if got := strings.Join(empty, ","); got != "powershell_library:stale,powershell_test:old_test" {
		t.Errorf("removed = %s, want only the stale generated-shape rules", got)
	}
}

func TestGenerateKeepsExistingLibraryName(t *testing.T) {
	file := buildFile(t, `powershell_library(name = "greet_lib", srcs = ["Greet.psd1", "Greet.psm1"])

powershell_binary(name = "greet", srcs = ["Hello.ps1"], deps = [":greet_lib"])
`)
	lang := NewLanguage()
	result := generateArgs(t, lang, "pkg/greet", file, greetPackage)
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	if got, want := names(result), "powershell_test:greet_test:Greet.Tests.ps1,powershell_library:greet_lib:Greet.psd1+Greet.psm1,powershell_binary:greet:Hello.ps1"; got != want {
		t.Errorf("generated %s, want %s", got, want)
	}
	if len(result.Empty) != 0 {
		t.Errorf("removed %d rules, want none", len(result.Empty))
	}
}

func TestGenerateWithoutSourcesRemovesOnlyOwnedRules(t *testing.T) {
	file := buildFile(t, `powershell_library(name = "greet", srcs = ["Greet.psm1"])

powershell_test(name = "pack_test", srcs = ["pack_test.ps1"])
`)
	result := generateArgs(t, NewLanguage(), "pkg/greet", file, map[string]string{"pack_test.ps1": ""})
	if got := names(result); got != "powershell_test:pack_test:pack_test.ps1" || len(result.Empty) != 1 || result.Empty[0].Name() != "greet" {
		t.Fatalf("rules = %s, empty = %v; want pack_test as written and only greet removed", got, result.Empty)
	}
}

func TestGenerateRequirementsManifestAlone(t *testing.T) {
	result := generateArgs(t, NewLanguage(), "pkg/root", nil, map[string]string{"PSGallery.requirements.psd1": "@{ Pester = '5.7.1' }\n"})
	if len(result.Gen) != 0 {
		t.Fatalf("generated %s for a lone requirements psd1", names(result))
	}
}

func TestGenerateFailsOnNameClaimedByHandwrittenRule(t *testing.T) {
	lang := NewLanguage()
	file := buildFile(t, "powershell_binary(name = \"greet\", srcs = [\"Hello.ps1\"])\n")
	result := generateArgs(t, lang, "pkg/greet", file, greetPackage)
	if got := names(result); got != "powershell_binary:greet:Hello.ps1" {
		t.Fatalf("generated %s, want only the written binary", got)
	}
	common.MustAs[*pwshLang](lang).AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	for _, want := range []string{`"greet" is claimed by generated powershell_library(pkg/greet) and existing powershell_binary`, "# gazelle:exclude"} {
		if !strings.Contains(msg, want) {
			t.Errorf("errors = %q, want it to contain %q", msg, want)
		}
	}
}

func TestImportsDedupeModuleAndManifest(t *testing.T) {
	lib := rule.NewRule(LibraryKind, "greet")
	lib.SetAttr("srcs", []string{"Greet.psd1", "Greet.psm1", "Other.psm1", "helper.ps1"})
	got := NewLanguage().Imports(nil, lib, nil)
	if len(got) != 2 || got[0] != (resolve.ImportSpec{Lang: languageName, Imp: "Greet"}) || got[1].Imp != "Other" {
		t.Errorf("imports = %+v, want one Greet and one Other", got)
	}
	if NewLanguage().Imports(nil, rule.NewRule(TestKind, "t"), nil) != nil {
		t.Error("tests export nothing")
	}
}

func TestResolveModuleNamesAreCaseSensitive(t *testing.T) {
	lang := common.MustAs[*pwshLang](NewLanguage())
	cfg := fixture.ResolverConfig(t, nil)
	lang.Configure(cfg, "app", nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	lib := rule.NewRule(LibraryKind, "greet")
	lib.SetAttr("srcs", []string{"Greet.psd1", "Greet.psm1"})
	index.AddRule(config.New(), lib, rule.EmptyFile("pkg/greet/BUILD.bazel", "pkg/greet"))
	index.Finish()

	test := rule.NewRule(TestKind, "app_test")
	lang.Resolve(cfg, index, nil, test, common.WrapImportSet([]string{"Greet", "Microsoft.PowerShell.Utility"}), label.New("", "app", "app_test"))
	if got := strings.Join(test.AttrStrings("deps"), ","); got != "//pkg/greet" || lang.Failed() {
		t.Fatalf("deps = %s (failed=%v), want //pkg/greet with stdlib skipped", got, lang.Failed())
	}
	lang.Resolve(cfg, index, nil, rule.NewRule(TestKind, "lower_test"), common.WrapImportSet([]string{"greet"}), label.New("", "app", "lower_test"))
	lang.AfterResolvingDeps(context.Background())
	msg := strings.Join(common.Messages(common.Errors.Take()), "\n")
	if !strings.Contains(msg, `unresolved import "greet"`) || !strings.Contains(msg, UnresolvedHint) || !strings.Contains(msg, `add "# gazelle:dx_ignore_import powershell greet" to app/BUILD.bazel`) {
		t.Errorf("errors = %q, want the unresolved hint and ignore remedy for lowercase greet", msg)
	}
}

func TestResolveMapsOwnModulesToRulesDx(t *testing.T) {
	lang := common.MustAs[*pwshLang](NewLanguage())
	cfg := fixture.ResolverConfig(t, nil)
	lang.Configure(cfg, "app", nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()

	for repo, apparentName := range fixture.RulesDxNames() {
		cfg.ModuleToApparentName = apparentName
		for module, target := range map[string]string{"BazelRunfiles": "runfiles", "DxCoverage": "dx_coverage"} {
			r := rule.NewRule(LibraryKind, "app")
			lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{module}), label.New("", "app", "app"))
			if got, want := strings.Join(r.AttrStrings("deps"), ","), "@"+repo+"//powershell:"+target; got != want || lang.Failed() {
				t.Errorf("%s: deps = %s (failed=%v), want %s", module, got, lang.Failed(), want)
			}
		}
	}
}

func TestResolveMapsUpstreamRunfilesModuleToRulesPowershell(t *testing.T) {
	lang := common.MustAs[*pwshLang](NewLanguage())
	cfg := fixture.ResolverConfig(t, nil)
	lang.Configure(cfg, "app", nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()

	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"Runfiles"}), label.New("", "app", "app"))
	if got, want := strings.Join(r.AttrStrings("deps"), ","), "@rules_powershell//powershell/runfiles"; got != want || lang.Failed() {
		t.Errorf("deps = %s (failed=%v), want %s", got, lang.Failed(), want)
	}
}

func TestResolveMapsLockedModulesToTheHub(t *testing.T) {
	lang := common.MustAs[*pwshLang](NewLanguage())
	cfg := fixture.ResolverConfig(t, nil)
	cfg.RepoRoot = t.TempDir()
	lock := `{"ecosystem": "powershell", "packages": [{"name": "powershell-yaml", "provides": ["powershell-yaml"]}]}`
	if err := os.WriteFile(filepath.Join(cfg.RepoRoot, "powershell.lock.json"), []byte(lock), 0o600); err != nil {
		t.Fatal(err)
	}
	lang.Configure(cfg, "", nil)
	index := resolve.NewRuleIndex(func(*rule.Rule, string) resolve.Resolver { return lang })
	index.Finish()

	r := rule.NewRule(LibraryKind, "app")
	lang.Resolve(cfg, index, nil, r, common.WrapImportSet([]string{"powershell-yaml"}), label.New("", "app", "app"))
	if got, want := strings.Join(r.AttrStrings("deps"), ","), "@psgallery//powershell-yaml"; got != want || lang.Failed() {
		t.Errorf("deps = %s (failed=%v), want %s", got, lang.Failed(), want)
	}
}

func TestGenerateBinariesForRunnableScripts(t *testing.T) {
	const shebang = "#!/usr/bin/env pwsh\n"
	files := map[string]string{
		"Deploy-App.ps1": shebang + ". $PSScriptRoot/Steps.ps1\nImport-Module Shared\n",
		"Steps.ps1":      shebang + "Import-Module Pester\n",
		"Profile.ps1":    "function Get-Greeting { 'hi' }\n",
	}
	covered := "powershell_binary(\n    name = \"deploy\",\n    srcs = [\n        \"Deploy-App.ps1\",\n        \"Steps.ps1\",\n    ],\n)\n"
	for _, tc := range []struct {
		name, build, want, imports string
	}{
		{name: "a script and what it sources", want: "powershell_binary:deploy_app_bin:Deploy-App.ps1+Steps.ps1", imports: "Pester,Shared"},
		{name: "a script a written binary runs", build: covered, want: "powershell_binary:deploy:Deploy-App.ps1+Steps.ps1", imports: "Pester,Shared"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var file *rule.File
			if tc.build != "" {
				file = buildFile(t, tc.build)
			}
			lang := NewLanguage()
			result := generateArgs(t, lang, "pkg/greet", file, files)
			if common.MustAs[*pwshLang](lang).Failed() {
				t.Fatal("generation failed")
			}
			if got := names(result); got != tc.want {
				t.Fatalf("rules = %s, want %s", got, tc.want)
			}
			if len(result.Empty) != 0 {
				t.Errorf("empty = %v", result.Empty)
			}
			if tc.imports == "" {
				return
			}
			if got := strings.Join(common.MustAs[common.ImportSet](result.Imports[0]).Names, ","); got != tc.imports {
				t.Errorf("imports = %s, want %s", got, tc.imports)
			}
		})
	}
}

func TestGenerateShipsTheFilesAManifestNames(t *testing.T) {
	files := map[string]string{
		"Greet.psd1": "@{\n  RootModule = 'Greet.psm1'\n" +
			"  RequiredAssemblies = @('lib/Mine.dll', 'System.Web', 'lib\\Other.dll')\n" +
			"  TypesToProcess = 'Greet.types.ps1xml'\n" +
			"  FormatsToProcess = @(\"$PSScriptRoot/Greet.format.ps1xml\")\n" +
			"  ScriptsToProcess = @('init/Start.ps1')\n" +
			"  FileList = 'Greet.psm1', '.\\about.txt'\n}\n",
		"Greet.psm1":          "function Get-Greeting { 'hi' }\n",
		"Greet.types.ps1xml":  "<Types/>\n",
		"Greet.format.ps1xml": "<Configuration/>\n",
		"about.txt":           "about\n",
		"lib/Mine.dll":        "",
		"lib/Other.dll":       "",
		"init/Start.ps1":      "Import-Module Shared\n",
	}
	lang := NewLanguage()
	result := generateArgs(t, lang, "pkg/greet", nil, files)
	if common.MustAs[*pwshLang](lang).Failed() {
		t.Fatal("generation failed")
	}
	if got, want := names(result), "powershell_library:greet:Greet.psd1+Greet.psm1+init/Start.ps1"; got != want {
		t.Fatalf("rules = %s, want %s", got, want)
	}
	want := []string{"Greet.format.ps1xml", "Greet.types.ps1xml", "about.txt", "lib/Mine.dll", "lib/Other.dll"}
	written := rule.EmptyFile("BUILD.bazel", "pkg/greet")
	result.Gen[0].Insert(written)
	written.Sync()
	if got := written.Rules[0].AttrStrings("data"); !slices.Equal(got, want) {
		t.Errorf("data = %v, want %v", got, want)
	}
	if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "Shared" {
		t.Errorf("library imports = %v", got)
	}
}

func TestGenerateReadsUTF16ScriptsByTheirByteOrderMark(t *testing.T) {
	text := "Import-Module Shared\n"
	for name, unit := range map[string]func(uint16) []byte{
		"little endian": func(u uint16) []byte { return []byte{byte(u), byte(u >> 8)} },
		"big endian":    func(u uint16) []byte { return []byte{byte(u >> 8), byte(u)} },
	} {
		var content []byte
		for _, u := range utf16.Encode([]rune("\ufeff" + text)) {
			content = append(content, unit(u)...)
		}
		result := generateArgs(t, NewLanguage(), "pkg/greet", nil, map[string]string{"Greet.psm1": string(content)})
		if len(result.Imports) != 1 {
			t.Fatalf("%s: generated %d rules, want one", name, len(result.Imports))
		}
		if got := common.MustAs[common.ImportSet](result.Imports[0]).Names; strings.Join(got, ",") != "Shared" {
			t.Errorf("%s: imports = %v, want Shared", name, got)
		}
	}
}
