package dispatch

import (
	"bytes"
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func testConfig() *config.Config {
	return &config.Config{
		Exts:                 map[string]any{},
		RepoRoot:             "/repo",
		ValidBuildFileNames:  []string{"BUILD.bazel"},
		ModuleToApparentName: func(string) string { return "" },
	}
}

func mustLoad(t *testing.T, path, pkg, content string) *rule.File {
	t.Helper()
	f, err := rule.LoadData(path, pkg, []byte(content))
	if err != nil {
		t.Fatalf("LoadData: %v", err)
	}
	return f
}

func TestComposedLanguagesSortedByName(t *testing.T) {
	var names []string
	for _, lang := range composedLanguages() {
		names = append(names, lang.Name())
	}
	if !sort.StringsAreSorted(names) {
		t.Errorf("composedLanguages() names are not sorted: %s", strings.Join(names, " "))
	}
}

func TestGenerateRulesRecordsOtherGenUnion(t *testing.T) {
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	cfg.Langs = []string{languageName}
	other := rule.NewRule("python_library", "handlers")
	res := l.GenerateRules(language.GenerateArgs{
		Config:   cfg,
		Dir:      "/repo/a",
		Rel:      "a",
		OtherGen: []*rule.Rule{other},
	})
	if len(res.Gen) != 0 {
		t.Fatalf("dispatch generates no rules, got %v", res.Gen)
	}
	if l.manifest != nil {
		t.Fatal("manifest must stay nil without DX_GENERATE_INTENDED")
	}
	if len(l.configs) != 1 {
		t.Fatalf("configs = %d, want 1", len(l.configs))
	}

	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	l2 := &dispatchLang{}
	l2.Before(context.Background())
	if l2.manifest == nil {
		t.Fatal("manifest must load with DX_GENERATE_INTENDED set")
	}
	if l2.manifest.Prefix != "dispatch" || !l2.manifest.IncludeOtherGen {
		t.Fatalf("recorder = %+v, want the dispatch prefix and the sibling rules", l2.manifest)
	}
	l2.GenerateRules(language.GenerateArgs{
		Config:   cfg,
		Dir:      t.TempDir(),
		Rel:      "a",
		OtherGen: []*rule.Rule{other},
	})
	if len(l2.manifest.Visited) != 1 {
		t.Fatalf("visited = %d, want 1", len(l2.manifest.Visited))
	}
	if len(l2.manifest.Visited[0].Gen) != 1 {
		t.Fatalf("union gen = %d, want 1", len(l2.manifest.Visited[0].Gen))
	}
}

func TestGenerateRulesFinishesPackagesOfLaterLanguages(t *testing.T) {
	for _, tc := range []struct {
		name  string
		langs []string
		want  []string
	}{
		{"all languages", nil, []string{"starlark_files", "module_srcs"}},
		{"without the finishing language", []string{"swift", languageName}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			t.Setenv(common.EnvIntendedManifest, filepath.Join(t.TempDir(), "intended.json"))
			c := freshConfig(t.TempDir())
			c.Langs = tc.langs
			root := mustLoad(t, "BUILD.bazel", "", "# gazelle:dx_module_srcs true\n")
			composedByName()["rust"]().Configure(c, "", root)
			l := &dispatchLang{}
			l.Before(context.Background())
			library := rule.NewRule("swift_library", "greeter")
			result := l.GenerateRules(language.GenerateArgs{Config: c, Dir: filepath.Join(c.RepoRoot, "greeter"), Rel: "greeter", OtherGen: []*rule.Rule{library}})
			var names []string
			for _, r := range result.Gen {
				names = append(names, r.Name())
			}
			if len(l.errors) != 0 || !slices.Equal(names, tc.want) || len(result.Imports) != len(names) {
				t.Errorf("generated %v with errors %v, want %v", names, common.Messages(l.errors), tc.want)
			}
			if recorded := l.manifest.Visited[0].Gen; len(recorded) != 1+len(tc.want) {
				t.Errorf("recorded %d rules, want the library and %v", len(recorded), tc.want)
			}
		})
	}
}

func TestUnionLoadsCoverAllExtensions(t *testing.T) {
	loads := unionApparentLoads(func(string) string { return "" })
	for _, want := range []string{
		"//elixir:defs.bzl",
		"//erlang:defs.bzl",
		"//powershell:defs.bzl",
		"//python:defs.bzl",
		"//rust:defs.bzl",
	} {
		if !slices.ContainsFunc(loads, func(load rule.LoadInfo) bool { return strings.HasSuffix(load.Name, want) }) {
			t.Errorf("union loads miss %s (have %+v)", want, loads)
		}
	}
}

func TestAfterResolvingDepsWritesManifest(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	gen := rule.NewRule("python_library", "handlers")
	gen.SetAttr("srcs", []string{"handlers.py"})
	l.GenerateRules(language.GenerateArgs{
		Config:   cfg,
		Dir:      t.TempDir(),
		Rel:      "a",
		OtherGen: []*rule.Rule{gen},
	})
	l.AfterResolvingDeps(context.Background())
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatalf("read manifest: %v", err)
	}
	var manifest common.IntendedManifest
	if unmarshalErr := json.Unmarshal(data, &manifest); unmarshalErr != nil {
		t.Fatalf("decode manifest: %v", unmarshalErr)
	}
	if manifest.Mode != "default" {
		t.Errorf("mode = %q, want default", manifest.Mode)
	}
	if len(manifest.Files) != 1 {
		t.Fatalf("files = %d, want 1 new file", len(manifest.Files))
	}
	if len(manifest.Files[0].CreateContent) == 0 {
		t.Error("new file must carry complete content")
	}
}

func TestAfterResolvingDepsEmitsInheritedIgnoreInScope(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateScope, `[{"element":"//a/b/...","dirs":["a/b"]}]`)
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	cfg.Exts = map[string]any{"cc": &common.IgnoreConfig{Ignores: []*common.IgnoreEntry{
		{Value: "foo", Path: "a", UsedBy: []string{"a/b"}},
	}}}
	l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: t.TempDir(), Rel: "a/b"})
	oldExit := exitProcess
	code := -1
	exitProcess = func(c int) { code = c }
	defer func() { exitProcess = oldExit }()
	l.AfterResolvingDeps(context.Background())
	if code != -1 {
		t.Fatalf("exit code = %d, errors = %v, want no exit", code, l.errors)
	}
	data, err := os.ReadFile(out)
	if err != nil {
		t.Fatalf("read manifest: %v", err)
	}
	var manifest common.IntendedManifest
	if unmarshalErr := json.Unmarshal(data, &manifest); unmarshalErr != nil {
		t.Fatalf("decode manifest: %v", unmarshalErr)
	}
	want := []common.IntendedIgnoredImport{{Path: "a", Language: "cc", Import: "foo", ScopeIndex: 0}}
	if !reflect.DeepEqual(manifest.IgnoredImports, want) {
		t.Fatalf("ignored imports = %+v, want %+v", manifest.IgnoredImports, want)
	}
}

func TestCollectUsedIgnores(t *testing.T) {
	entry := func(value, path string, usedBy ...string) *common.IgnoreEntry {
		return &common.IgnoreEntry{Value: value, Path: path, UsedBy: usedBy}
	}
	ignores := func(langs map[string][]*common.IgnoreEntry) *config.Config {
		cfg := testConfig()
		cfg.Exts = map[string]any{}
		for lang, entries := range langs {
			cfg.Exts[lang] = &common.IgnoreConfig{Ignores: entries}
		}
		return cfg
	}
	inherited := entry("v", "a", "a/c")
	l := &dispatchLang{configs: []*config.Config{
		ignores(map[string][]*common.IgnoreEntry{"vue": {inherited}, "cc": {entry("y", "b", "b"), entry("x", "b", "b"), entry("unused", "b")}}),
		nil,
		ignores(map[string][]*common.IgnoreEntry{"vue": {inherited, entry("v", "a", "a/b")}, "avro": {entry("z", "b", "b")}}),
	}}
	want := []common.IgnoredImport{
		{Path: "a", Language: "vue", Value: "v", UsedBy: []string{"a/b", "a/c"}},
		{Path: "b", Language: "avro", Value: "z", UsedBy: []string{"b"}},
		{Path: "b", Language: "cc", Value: "x", UsedBy: []string{"b"}},
		{Path: "b", Language: "cc", Value: "y", UsedBy: []string{"b"}},
	}
	if got := l.collectUsedIgnores(); !reflect.DeepEqual(got, want) {
		t.Fatalf("ignores = %+v, want %+v", got, want)
	}
}

func readManifest(t *testing.T, path string) common.IntendedManifest {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatalf("ReadFile manifest: %v", err)
	}
	var manifest common.IntendedManifest
	if unmarshalErr := json.Unmarshal(data, &manifest); unmarshalErr != nil {
		t.Fatalf("Unmarshal manifest: %v", unmarshalErr)
	}
	return manifest
}

func readFailedManifest(t *testing.T, path string) common.IntendedManifest {
	t.Helper()
	manifest := readManifest(t, path)
	if manifest.Result != common.IntendedResultFailed || len(manifest.Files) != 0 {
		t.Fatalf("manifest = %+v, want a failed result without files", manifest)
	}
	for _, scope := range manifest.Scopes {
		if scope.ResultsComplete {
			t.Fatalf("scope %+v is complete in a failure manifest", scope)
		}
	}
	return manifest
}

func TestAfterResolvingDepsFailsClosedOnBadScope(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateScope, `[{"element":"//a:one","dirs":["a"]}]`)
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	gen := rule.NewRule("python_library", "handlers")
	gen.SetAttr("srcs", []string{"handlers.py"})
	l.GenerateRules(language.GenerateArgs{
		Config:   cfg,
		Dir:      t.TempDir(),
		Rel:      "elsewhere",
		OtherGen: []*rule.Rule{gen},
	})
	code, errOut := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	if !strings.HasPrefix(errOut.String(), "Generation failed:\n") || strings.Count(errOut.String(), "\n") < 2 {
		t.Fatalf("stderr = %q, want the scope mismatch under one header", errOut.String())
	}
	manifest := readFailedManifest(t, out)
	if len(manifest.Errors) == 0 || manifest.Errors[0].Language != languageName {
		t.Fatalf("manifest errors = %+v, want the scope error", manifest.Errors)
	}
}

func TestAfterResolvingDepsWithoutManifestEnvWritesNothing(t *testing.T) {
	t.Setenv(common.EnvIntendedManifest, "")
	l := &dispatchLang{}
	l.Before(context.Background())
	common.Errors.Add(common.GenerationError{Language: "go", Message: "go: boom"})
	code, _ := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	if l.manifest != nil {
		t.Fatalf("manifest recorder = %+v, want nil", l.manifest)
	}
}

func TestCollectUsedIgnoresCoversEveryIgnoreLanguage(t *testing.T) {
	cfg := testConfig()
	cfg.Exts = map[string]any{}
	names := ignoreLanguages()
	for _, name := range names {
		cfg.Exts[name] = &common.IgnoreConfig{Ignores: []*common.IgnoreEntry{{Value: "v", Path: "pkg/" + name, UsedBy: []string{"pkg/" + name}}}}
	}
	got := (&dispatchLang{configs: []*config.Config{cfg}}).collectUsedIgnores()
	if len(got) != len(names) {
		t.Fatalf("ignores = %+v, want one per language in %v", got, names)
	}
	for i, name := range names {
		want := common.IgnoredImport{Path: "pkg/" + name, Language: name, Value: "v", UsedBy: []string{"pkg/" + name}}
		if !reflect.DeepEqual(got[i], want) {
			t.Errorf("ignore %d = %+v, want %+v", i, got[i], want)
		}
	}
}

func stubExit(t *testing.T) (*int, *bytes.Buffer) {
	t.Helper()
	oldExit, oldStderr := exitProcess, stderr
	code := -1
	var out bytes.Buffer
	exitProcess = func(c int) { code = c }
	stderr = &out
	t.Cleanup(func() { exitProcess, stderr = oldExit, oldStderr })
	return &code, &out
}

func TestAfterResolvingDepsReportsEveryLanguage(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	l := &dispatchLang{}
	l.Before(context.Background())
	common.Errors.Add(common.GenerationError{Language: "go", Message: "go: //b:b: unresolved import \"x\""})
	common.Errors.Add(common.GenerationError{Language: "cc", Message: "cc: //a:a: unresolved import \"y\""})
	code, errOut := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	want := "Generation failed:\ncc: //a:a: unresolved import \"y\"\ngo: //b:b: unresolved import \"x\"\n"
	if errOut.String() != want {
		t.Fatalf("stderr = %q, want %q", errOut.String(), want)
	}
	if got := common.Errors.Take(); got != nil {
		t.Fatalf("sink after report = %#v, want empty", got)
	}
	manifest := readFailedManifest(t, out)
	if len(manifest.Errors) != 2 || manifest.Errors[0].Language != "cc" || manifest.Errors[1].Language != "go" {
		t.Fatalf("manifest errors = %+v, want cc then go", manifest.Errors)
	}
}

func TestBeforeFailsClosedOnBadGenerateMode(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "bogus")
	l := &dispatchLang{}
	l.Before(context.Background())
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "must be") {
		t.Fatalf("errors = %v, want one generate-mode rejection", l.errors)
	}
	if l.manifest != nil {
		t.Fatal("manifest must stay nil after a load failure")
	}
}

type stubLang struct {
	language.BaseLang
}

func ignoreFile(values ...string) *rule.File {
	f := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	for _, v := range values {
		f.Directives = append(f.Directives, rule.Directive{Key: "dx_ignore_import", Value: v})
	}
	return f
}

func TestConfigureRejectsUnknownIgnoreLanguage(t *testing.T) {
	cases := []struct {
		value string
		want  string
	}{
		{value: "cobol requests", want: `unknown language "cobol"`},
		{value: "ts react", want: `unknown language "ts"`},
		{value: "", want: "malformed"},
		{value: "python requests"},
		{value: "protobuf google/api/annotations.proto"},
		{value: "avro shared/event.avsc"},
		{value: "go go b", want: "malformed"},
		{value: "rust a b c", want: "malformed"},
	}
	for _, tc := range cases {
		l := &dispatchLang{}
		l.Configure(testConfig(), "pkg", ignoreFile(tc.value))
		if tc.want == "" {
			if len(l.errors) != 0 {
				t.Errorf("%q: errors = %v, want none", tc.value, l.errors)
			}
			continue
		}
		if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, tc.want) || !strings.Contains(l.errors[0].Message, "//pkg") {
			t.Errorf("%q: errors = %v, want one containing %q", tc.value, l.errors, tc.want)
			continue
		}
		if strings.HasPrefix(tc.want, "unknown") && (!strings.Contains(l.errors[0].Message, "use one of:") || !strings.Contains(l.errors[0].Message, "python")) {
			t.Errorf("%q: error %q must list the accepted languages", tc.value, l.errors[0].Message)
		}
	}
	l := &dispatchLang{}
	f := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	f.Directives = []rule.Directive{{Key: "resolve", Value: "cobol requests //x"}}
	l.Configure(testConfig(), "pkg", f)
	if len(l.errors) != 0 {
		t.Errorf("non-ignore directive errors = %v, want none", l.errors)
	}
}

func TestIgnoreLanguageNamesCoverComposed(t *testing.T) {
	names := ignoreLanguages()
	if !sort.StringsAreSorted(names) {
		t.Errorf("names = %v, want sorted", names)
	}
	set := map[string]bool{}
	for _, name := range names {
		if set[name] {
			t.Errorf("duplicate name %q", name)
		}
		set[name] = true
	}
	if set[languageName] {
		t.Errorf("names = %v, must not contain %q", names, languageName)
	}
	for _, lang := range composedLanguages() {
		if !set[lang.Name()] {
			t.Errorf("composed language %q missing from %v", lang.Name(), names)
		}
	}
	langs := append(composedLanguages(), &stubLang{}, composedLanguages()[0])
	got := ignoreLanguageNames(langs)
	if strings.Join(got, ",") != strings.Join(names, ",") {
		t.Errorf("names with stub = %v, want %v", got, names)
	}
}

func TestAfterResolvingDepsFailsOnUnknownIgnoreLanguage(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	l := &dispatchLang{}
	l.Before(context.Background())
	l.Configure(testConfig(), "", ignoreFile("cobol requests"))
	code, errOut := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, `unknown language "cobol"`) || !strings.Contains(errOut.String(), `unknown language "cobol"`) {
		t.Fatalf("errors = %v, stderr = %q, want the unknown language", l.errors, errOut.String())
	}
	readFailedManifest(t, out)
}

func langFile(value string) *rule.File {
	f := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	f.Directives = append(f.Directives, rule.Directive{Key: "lang", Value: value})
	return f
}

func TestConfigureRejectsLangWithoutDispatch(t *testing.T) {
	cases := []struct {
		name    string
		langs   []string
		file    *rule.File
		wantErr bool
	}{
		{name: "go", langs: []string{"go"}, file: langFile("go"), wantErr: true},
		{name: "go,python", langs: []string{"go", "python"}, file: langFile("go,python"), wantErr: true},
		{name: "with dispatch", langs: []string{"go", languageName}, file: langFile("go," + languageName)},
		{name: "empty", langs: nil, file: langFile("")},
		{name: "inherited", langs: []string{"go"}, file: rule.EmptyFile("pkg/BUILD.bazel", "pkg")},
	}
	for _, tc := range cases {
		l := &dispatchLang{}
		c := testConfig()
		c.Langs = tc.langs
		l.Configure(c, "pkg", tc.file)
		if !tc.wantErr {
			if len(l.errors) != 0 {
				t.Errorf("%s: errors = %v, want none", tc.name, l.errors)
			}
			continue
		}
		if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "//pkg") || !strings.Contains(l.errors[0].Message, languageName) {
			t.Errorf("%s: errors = %v, want one naming //pkg and %s", tc.name, l.errors, languageName)
		}
	}
	l := &dispatchLang{}
	l.Configure(nil, "pkg", langFile("go"))
	if len(l.errors) != 0 {
		t.Errorf("nil config errors = %v, want none", l.errors)
	}
}

func TestAfterResolvingDepsFailsOnLangWithoutDispatch(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	l := &dispatchLang{}
	l.Before(context.Background())
	c := testConfig()
	c.Langs = []string{"go"}
	l.Configure(c, "", langFile("go"))
	code, _ := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	readFailedManifest(t, out)
}

func TestScriptLanguagesAreComposed(t *testing.T) {
	names := make(map[string]bool)
	for _, lang := range composedLanguages() {
		names[lang.Name()] = true
	}
	for _, name := range common.ScriptLanguages {
		if !names[name] {
			t.Errorf("script language %q is not composed", name)
		}
	}
}

func TestOnlyDispatchWritesTheManifest(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	for _, lang := range composedLanguages() {
		lm, ok := lang.(language.LifecycleManager)
		if !ok {
			continue
		}
		lm.Before(context.Background())
		lm.AfterResolvingDeps(context.Background())
		if _, err := os.Stat(out); !os.IsNotExist(err) {
			t.Fatalf("language %s wrote the intended manifest (stat err = %v)", lang.Name(), err)
		}
	}
	l := &dispatchLang{}
	l.Before(context.Background())
	l.AfterResolvingDeps(context.Background())
	if _, err := os.Stat(out); err != nil {
		t.Fatalf("dispatch did not write the manifest: %v", err)
	}
}

const androidTestManifest = `<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="org.example.adoptandroid">
    <uses-sdk android:minSdkVersion="33" android:targetSdkVersion="33" />
    <uses-permission android:name="android.permission.VIBRATE" />
</manifest>
`

func androidCheck(t *testing.T, build string, files map[string]string) (*dispatchLang, *rule.File) {
	t.Helper()
	dir := t.TempDir()
	for name, content := range files {
		p := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(content), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	f := mustLoad(t, filepath.Join(dir, "BUILD.bazel"), "app", build)
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	cfg.Langs = []string{languageName}
	res := l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir, Rel: "app", File: f})
	if len(res.Gen) != 0 || len(res.Empty) != 0 || len(res.Imports) != 0 {
		t.Fatalf("android check must generate nothing, got %+v", res)
	}
	return l, f
}

func apkBuild(attrs string) string {
	return "android_apk(\n    name = \"adopt_apk\",\n" + attrs + "    deps = [\":native\"],\n)\n"
}

func wantAndroidErrors(t *testing.T, l *dispatchLang, want ...string) {
	t.Helper()
	if len(l.errors) != len(want) {
		t.Fatalf("errors = %q, want %d", common.Messages(l.errors), len(want))
	}
	for i, w := range want {
		if !strings.Contains(l.errors[i].Message, w) {
			t.Errorf("error %d = %q, want containing %q", i, l.errors[i].Message, w)
		}
	}
}

func TestAndroidCustomManifestMatches(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    min_os = {\"android\": \"33\"},\n    app_id = \"org.example.adoptandroid\",\n    manifest = \"src/main/AndroidManifest.xml\",\n"),
		map[string]string{"src/main/AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l)
}

func TestAndroidManifestPackageMismatchFails(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    app_id = \"org.example.other\",\n    manifest = \"AndroidManifest.xml\",\n"),
		map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l, `android: //app:adopt_apk: manifest AndroidManifest.xml declares package "org.example.adoptandroid", want "org.example.other"`)
}

func TestAndroidCustomPackageWins(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    app_id = \"org.example.other\",\n    custom_package = \"org.example.adoptandroid\",\n    manifest = \":AndroidManifest.xml\",\n"),
		map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l)
}

func TestAndroidMinOSMismatchFails(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    min_os = {\"android\": \"31\"},\n    app_id = \"org.example.adoptandroid\",\n    manifest = \"AndroidManifest.xml\",\n"),
		map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l, "declares minSdkVersion 33, but min_os is 31")
}

func TestAndroidMalformedManifestFails(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    app_id = \"org.example.adoptandroid\",\n    manifest = \"AndroidManifest.xml\",\n"),
		map[string]string{"AndroidManifest.xml": "<manifest><uses-sdk></manifest>"})
	wantAndroidErrors(t, l, "android: //app:adopt_apk: manifest AndroidManifest.xml: malformed manifest")
}

func TestAndroidReportsAnUnreadableManifest(t *testing.T) {
	build := apkBuild("    app_id = \"org.example.adoptandroid\",\n    manifest = \"src/AndroidManifest.xml\",\n")
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
	}{
		{"readable", map[string]string{"src/AndroidManifest.xml": androidTestManifest}, nil},
		{"missing", nil, nil},
		{"unreadable", map[string]string{"src/AndroidManifest.xml/file": ""}, []string{"android: app: read src/AndroidManifest.xml: "}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			l, _ := androidCheck(t, build, tc.files)
			wantAndroidErrors(t, l, tc.want...)
		})
	}
}

func TestAndroidGeneratedManifestSkipped(t *testing.T) {
	build := "filegroup(\n    name = \"x_manifest\",\n    srcs = [\"x_manifest\"],\n)\n\n" + apkBuild("    app_id = \"org.example.other\",\n    manifest = \":x_manifest\",\n")
	l, _ := androidCheck(t, build, map[string]string{"x_manifest": androidTestManifest})
	wantAndroidErrors(t, l)
	l, _ = androidCheck(t, apkBuild("    app_id = \"org.example.other\",\n    manifest = \"//other:AndroidManifest.xml\",\n"), nil)
	wantAndroidErrors(t, l)
}

func TestAndroidSelectSkipped(t *testing.T) {
	l, _ := androidCheck(t, apkBuild("    app_id = select({\"//conditions:default\": \"org.example.other\"}),\n    min_os = select({\"//conditions:default\": {\"android\": \"31\"}}),\n    manifest = \"AndroidManifest.xml\",\n"),
		map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l)
	l, _ = androidCheck(t, apkBuild("    app_id = \"org.example.other\",\n    manifest = select({\"//conditions:default\": \"AndroidManifest.xml\"}),\n"),
		map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l)
}

func TestAndroidAbisNeverChecked(t *testing.T) {
	build := apkBuild("    platforms = [\"//platforms:mips\"],\n    app_id = \"org.example.adoptandroid\",\n    manifest = \"AndroidManifest.xml\",\n")
	l, f := androidCheck(t, build, map[string]string{"AndroidManifest.xml": androidTestManifest})
	wantAndroidErrors(t, l)
	if got := strings.Join(f.Rules[0].AttrStrings("platforms"), ","); got != "//platforms:mips" {
		t.Errorf("platforms = %q, want //platforms:mips unchanged", got)
	}
}

func TestAndroidCheckWritesNothing(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateMode, "default")
	build := apkBuild("    app_id = \"org.example.other\",\n    manifest = \"AndroidManifest.xml\",\n")
	l, f := androidCheck(t, build, map[string]string{"AndroidManifest.xml": androidTestManifest})
	if len(l.manifest.Visited) != 1 || len(l.manifest.Visited[0].Gen) != 0 {
		t.Fatalf("visited = %+v, want one visit with no rules", l.manifest.Visited)
	}
	if want := mustLoad(t, "BUILD.bazel", "app", build).Format(); !bytes.Equal(f.Format(), want) {
		t.Errorf("file changed:\n%s", f.Format())
	}
	wantAndroidErrors(t, l, "declares package")
}

func TestAndroidNilFile(t *testing.T) {
	l := &dispatchLang{}
	checkAndroid(language.GenerateArgs{Rel: "app"}, l.fail)
	wantAndroidErrors(t, l)
}

func TestAfterResolvingDepsRestoresBuildFilesOnFailure(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	dir := t.TempDir()
	existing := filepath.Join(dir, "BUILD.bazel")
	created := filepath.Join(dir, "BUILD")
	if err := os.WriteFile(existing, []byte("# custom\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	l := &dispatchLang{}
	l.Before(context.Background())
	cfg := testConfig()
	cfg.ValidBuildFileNames = []string{"BUILD.bazel", "BUILD"}
	l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir})
	if err := os.WriteFile(existing, []byte("# generated\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(created, []byte("# generated\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	common.Errors.Add(common.GenerationError{Language: "go", Message: "go: unresolved import"})
	code, _ := stubExit(t)
	l.AfterResolvingDeps(context.Background())
	if *code != 1 {
		t.Fatalf("exit code = %d, want 1", *code)
	}
	if got, err := os.ReadFile(existing); err != nil || string(got) != "# custom\n" {
		t.Fatalf("existing BUILD = %q, %v, want original bytes", got, err)
	}
	if _, err := os.Stat(created); !os.IsNotExist(err) {
		t.Fatalf("created BUILD stat = %v, want removed", err)
	}
	readFailedManifest(t, out)
}

func TestAfterResolvingDepsListsUnplacedImports(t *testing.T) {
	file := common.Fix{File: "a/BUILD.bazel", Directive: "# gazelle:dx_ignore_import go x"}
	unresolved := common.GenerationError{Language: "go", Message: "go: unresolved", Kind: common.KindUnresolvedImport, Fix: file, Package: common.InPackage("a"), Import: "x"}
	ambiguous := common.GenerationError{Language: "cc", Message: "cc: ambiguous", Kind: common.KindAmbiguousImport, Fix: file}
	other := common.GenerationError{Language: "go", Message: "go: cannot parse"}
	for _, tc := range []struct {
		name   string
		list   string
		errors []common.GenerationError
		want   []common.BuildNotice
	}{
		{"only unplaced imports", "1", []common.GenerationError{unresolved, ambiguous}, []common.BuildNotice{
			{Path: "a/BUILD.bazel", Message: "cc: ambiguous", Fix: file},
			{Path: "a/BUILD.bazel", Message: "go: unresolved", Fix: file, Unresolved: &common.UnresolvedImport{Language: "go", Package: "a", Import: "x"}},
		}},
		{"beside another error", "1", []common.GenerationError{unresolved, other}, nil},
		{"not asked to list", "", []common.GenerationError{unresolved}, nil},
		{"the next run lists", common.ListUnresolvedNextRun, []common.GenerationError{unresolved}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			out := filepath.Join(t.TempDir(), "intended.json")
			t.Setenv(common.EnvIntendedManifest, out)
			t.Setenv(common.EnvListUnresolved, tc.list)
			dir := t.TempDir()
			build := filepath.Join(dir, "BUILD.bazel")
			l := &dispatchLang{}
			l.Before(context.Background())
			cfg := testConfig()
			cfg.ValidBuildFileNames = []string{"BUILD.bazel"}
			l.GenerateRules(language.GenerateArgs{Config: cfg, Dir: dir})
			if err := os.WriteFile(build, []byte("# generated\n"), 0o644); err != nil {
				t.Fatal(err)
			}
			common.Errors.Add(tc.errors...)
			code, printed := stubExit(t)
			l.AfterResolvingDeps(context.Background())
			_, statErr := os.Stat(build)
			if tc.want == nil && (printed.Len() == 0) != (tc.list == common.ListUnresolvedNextRun) {
				t.Fatalf("printed %q", printed.String())
			}
			if tc.want == nil {
				if *code != 1 || !os.IsNotExist(statErr) {
					t.Fatalf("exit code = %d, BUILD stat = %v, want 1 and no file", *code, statErr)
				}
				readFailedManifest(t, out)
				return
			}
			if *code != -1 || statErr != nil {
				t.Fatalf("exit code = %d, BUILD stat = %v, want no exit and the file", *code, statErr)
			}
			if got := readManifest(t, out).DepNotices; !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("dep notices = %v, want %v", got, tc.want)
			}
		})
	}
}

func TestFailureManifestCarriesPackages(t *testing.T) {
	out := filepath.Join(t.TempDir(), "intended.json")
	t.Setenv(common.EnvIntendedManifest, out)
	t.Setenv(common.EnvGenerateScope, `[{"element":"//a:one","dirs":["a"]}]`)
	l := &dispatchLang{}
	l.Before(context.Background())
	l.fail(common.InPackage(""), "lang: root")
	l.fail(common.InPackage("a"), "lang: a")
	l.fail(common.UnknownPackage, "lang: unknown")
	stubExit(t)
	l.AfterResolvingDeps(context.Background())
	var got []string
	for _, e := range readFailedManifest(t, out).Errors {
		switch {
		case e.Package == nil:
			got = append(got, e.Message+"=unset")
		default:
			got = append(got, e.Message+"="+*e.Package)
		}
	}
	want := []string{"lang: unknown=unset", "lang: root=", "lang: a=a"}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("manifest error packages = %v, want %v", got, want)
	}
}

func TestConfigureFixtureTestonlyIsInherited(t *testing.T) {
	l := &dispatchLang{}
	if !slices.Contains(l.KnownDirectives(), common.FixtureTestonlyDirective) {
		t.Fatalf("KnownDirectives() = %v, want %s", l.KnownDirectives(), common.FixtureTestonlyDirective)
	}
	root := testConfig()
	f := rule.EmptyFile("BUILD.bazel", "")
	f.Directives = []rule.Directive{{Key: common.FixtureTestonlyDirective, Value: "true"}}
	l.Configure(root, "", f)
	child := root.Clone()
	l.Configure(child, "pkg/tests/fixtures/demo", nil)
	if !common.FixtureTestonly(child, "pkg/tests/fixtures/demo") {
		t.Error("child config lost # gazelle:dx_fixture_testonly true")
	}
	off := rule.EmptyFile("BUILD.bazel", "pkg")
	off.Directives = []rule.Directive{{Key: common.FixtureTestonlyDirective, Value: "false"}}
	grandchild := child.Clone()
	l.Configure(grandchild, "pkg", off)
	if common.FixtureTestonly(grandchild, "pkg/tests/fixtures/demo") || !common.FixtureTestonly(child, "pkg/tests/fixtures/demo") {
		t.Error("false in a child package must turn the marking off there only")
	}
	if len(l.errors) != 0 {
		t.Errorf("errors = %v, want none", l.errors)
	}
}

func TestConfigureRejectsBadFixtureTestonly(t *testing.T) {
	l := &dispatchLang{}
	f := rule.EmptyFile("pkg/BUILD.bazel", "pkg")
	f.Directives = []rule.Directive{{Key: common.FixtureTestonlyDirective, Value: "yes please"}}
	c := testConfig()
	l.Configure(c, "pkg", f)
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "dx_fixture_testonly: //pkg: want true or false") {
		t.Errorf("errors = %v, want the bad value reported", l.errors)
	}
	if common.FixtureTestonly(c, "pkg/tests") {
		t.Error("a bad value turned the marking on")
	}
}

func TestConfigureRejectsUnknownDxDirective(t *testing.T) {
	l := &dispatchLang{}
	f := rule.EmptyFile("BUILD.bazel", "pkg")
	f.Directives = []rule.Directive{
		{Key: "dx_module_srcs", Value: "true"},
		{Key: "dx_externl", Value: "go go.mod"},
		{Key: "resolve", Value: "go x //y"},
	}
	l.Configure(testConfig(), "pkg", f)
	if len(l.errors) != 1 || !strings.Contains(l.errors[0].Message, "unknown directive # gazelle:dx_externl") {
		t.Fatalf("errors = %v, want one unknown directive error", l.errors)
	}
}
