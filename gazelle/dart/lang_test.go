package dart

import (
	"context"
	"os"
	"path/filepath"
	"slices"
	"sort"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
	"github.com/devhusdk/rules_dx/gazelle/common/linktest"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
)

func generate(t *testing.T, files map[string]string, build string) (language.GenerateResult, []string) {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "pkg", "greet")
	regular := treetest.Write(t, dir, files)
	args := language.GenerateArgs{Config: &config.Config{RepoRoot: root, ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}}, Dir: dir, Rel: "pkg/greet", RegularFiles: regular}
	if build != "" {
		f, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "pkg/greet", []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args.File = f
	}
	common.ConfigureExcludes(args.Config, args.Rel, args.File)
	lang := NewLanguage()
	lm := common.MustAs[language.LifecycleManager](lang)
	lm.Before(context.Background())
	result := lang.GenerateRules(args)
	lm.AfterResolvingDeps(context.Background())
	var msgs []string
	for _, e := range common.Errors.Take() {
		msgs = append(msgs, e.Message)
	}
	return result, msgs
}

func summary(result language.GenerateResult) []string {
	var out []string
	for _, r := range result.Gen {
		if r.Kind() == MetadataKind {
			continue
		}
		out = append(out, r.Kind()+" "+r.Name()+" main="+r.AttrString("main")+" srcs="+strings.Join(r.AttrStrings("srcs"), ","))
	}
	sort.Strings(out)
	return out
}

const pubspec = "name: greet\ndependencies:\n  collection: any\ndev_dependencies:\n  test: any\n"

func TestGeneratePubLayout(t *testing.T) {
	result, errs := generate(t, map[string]string{
		"pubspec.yaml":         pubspec,
		"lib/greet.dart":       "import 'src/a.dart';\nimport 'package:collection/collection.dart';\nimport 'package:greet/src/a.dart';\n",
		"lib/src/a.dart":       "",
		"bin/greet.dart":       "import 'package:greet/greet.dart';\nimport 'src/b.dart';\n",
		"bin/src/b.dart":       "",
		"bin/tool.dart":        "",
		"test/greet_test.dart": "import 'package:test/test.dart';\nimport 'helper.dart';\n",
		"test/sub/x_test.dart": "",
		"test/helper.dart":     "",
	}, "")
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	want := []string{
		"dart_binary greet_bin main=bin/greet.dart srcs=bin/src/b.dart",
		"dart_binary tool main=bin/tool.dart srcs=",
		"dart_library greet main= srcs=lib/greet.dart,lib/src/a.dart",
		"dart_test greet_test main=test/greet_test.dart srcs=test/helper.dart",
		"dart_test sub_x_test main=test/sub/x_test.dart srcs=",
	}
	got := summary(result)
	if strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("got\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

func TestHelpersGoOnlyToTheEntriesThatReachThem(t *testing.T) {
	files := map[string]string{
		"pubspec.yaml":                pubspec,
		"lib/greet.dart":              "",
		"bin/greet.dart":              "import 'src/run.dart';\n",
		"bin/other.dart":              "",
		"bin/src/run.dart":            "import 'stub.dart' if (dart.library.io) 'native.dart';\n",
		"bin/src/stub.dart":           "",
		"bin/src/native.dart":         "",
		"bin/src/unused.dart":         "",
		"test/deep_test.dart":         "import 'support/deep.dart';\n",
		"test/plain_test.dart":        "import 'package:test/test.dart';\n",
		"test/support/deep.dart":      "export '../shared.dart';\npart 'deep_part.dart';\n",
		"test/support/deep_part.dart": "part of 'deep.dart';\n",
		"test/shared.dart":            "import 'package:collection/collection.dart';\n",
		"test/unused.dart":            "import 'package:undeclared/undeclared.dart';\n",
		"test/listed.dart":            "",
	}
	shared := []string{
		"dart_binary greet_bin main=bin/greet.dart srcs=bin/src/native.dart,bin/src/run.dart,bin/src/stub.dart",
		"dart_binary other main=bin/other.dart srcs=",
		"dart_library greet main= srcs=lib/greet.dart",
		"dart_test deep_test main=test/deep_test.dart srcs=test/shared.dart,test/support/deep.dart,test/support/deep_part.dart",
	}
	const plain = "dart_test plain_test main=test/plain_test.dart srcs="
	const reason = " is in no target: no program, test or library of this package imports it; import it or delete it"
	for name, tc := range map[string]struct {
		build    string
		rules    []string
		unplaced []string
	}{
		"new package":      {"", []string{plain}, []string{"test/listed.dart", "test/unused.dart"}},
		"old helper lists": {"dart_test(name = \"plain_test\", srcs = [\"test/listed.dart\", \"test/unused.dart\"], main = \"test/plain_test.dart\")\n", []string{plain}, []string{"test/listed.dart", "test/unused.dart"}},
		"own name":         {"dart_test(name = \"mine\", srcs = [\"test/unused.dart\"], main = \"test/plain_test.dart\")\n", []string{"dart_test mine main=test/plain_test.dart srcs=test/unused.dart"}, []string{"test/listed.dart"}},
		"default main":     {"dart_test(name = \"listed\")\n", []string{"dart_test listed main= srcs=", plain}, []string{"test/unused.dart"}},
		"own library":      {"dart_library(name = \"listed\", srcs = [\"test/listed.dart\"])\n", []string{plain, "dart_library listed main= srcs=test/listed.dart"}, []string{"test/unused.dart"}},
	} {
		t.Run(name, func(t *testing.T) {
			want := slices.Sorted(slices.Values(append(slices.Clone(shared), tc.rules...)))
			common.TakeSkippedFiles()
			result, errs := generate(t, files, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			if got := summary(result); strings.Join(got, "\n") != strings.Join(want, "\n") {
				t.Errorf("got\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
			}
			if gone := slices.ContainsFunc(result.Empty, func(r *rule.Rule) bool { return r.Kind() == LibraryKind }); gone {
				t.Error("a handwritten library of helpers is deleted")
			}
			var notices []common.BuildNotice
			for _, file := range append([]string{"bin/src/unused.dart"}, tc.unplaced...) {
				file = "pkg/greet/" + file
				notices = append(notices, common.BuildNotice{Path: file, Message: file + reason})
			}
			if got := common.TakeSkippedFiles(); !slices.Equal(got, notices) {
				t.Errorf("notices = %q, want %q", got, notices)
			}
		})
	}
}

func TestHelpersOfAProgramWithoutATargetAreNamed(t *testing.T) {
	files := map[string]string{
		"pubspec.yaml":        pubspec,
		"bin/tool.dart":       "import 'src/h.dart';\nimport 'src/shared.dart';\n",
		"bin/other.dart":      "import 'src/shared.dart';\n",
		"bin/src/h.dart":      "",
		"bin/src/shared.dart": "",
	}
	const taken = "filegroup(name = \"tool\")\n"
	for name, tc := range map[string]struct {
		build string
		want  []common.BuildNotice
	}{
		"free name":               {"", nil},
		"taken name":              {taken, []common.BuildNotice{{Path: "pkg/greet/bin/src/h.dart", Message: "pkg/greet/bin/src/h.dart is in no target: only bin/tool.dart imports it, and that gets no target"}}},
		"in a handwritten target": {taken + "dart_library(name = \"h\", srcs = [\"bin/src/h.dart\"])\n", nil},
	} {
		t.Run(name, func(t *testing.T) {
			common.TakeSkippedFiles()
			result, errs := generate(t, files, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			if got := common.TakeSkippedFiles(); !slices.Equal(got, tc.want) {
				t.Errorf("notices = %q, want %q\n%s", got, tc.want, strings.Join(summary(result), "\n"))
			}
		})
	}
}

func TestAHelperOfAHandwrittenLibraryIsADependency(t *testing.T) {
	files := map[string]string{
		"pubspec.yaml":            "name: greet\n",
		"test/greet_test.dart":    "import 'support/fake.dart';\nimport 'local.dart';\n",
		"test/local.dart":         "import 'support/fake.dart';\n",
		"test/support/fake.dart":  "import 'store.dart';\n",
		"test/support/store.dart": "",
	}
	for name, tc := range map[string]struct {
		build      string
		srcs, deps []string
	}{
		"no library":   {"", []string{"test/local.dart", "test/support/fake.dart", "test/support/store.dart"}, nil},
		"listed":       {"dart_library(name = \"fakes\", srcs = [\"test/support/fake.dart\", \"test/support/store.dart\"])\n", []string{"test/local.dart"}, []string{":fakes"}},
		"globbed":      {"dart_library(name = \"fakes\", srcs = glob([\"test/support/*.dart\"]))\n", []string{"test/local.dart"}, []string{":fakes"}},
		"another rule": {"filegroup(name = \"fakes\", srcs = [\"test/support/fake.dart\"])\n", []string{"test/local.dart", "test/support/fake.dart", "test/support/store.dart"}, nil},
	} {
		t.Run(name, func(t *testing.T) {
			merged := fixture.MergeDeps(t, NewLanguage, files, tc.build)
			file, err := rule.LoadData("BUILD.bazel", "app", []byte(merged))
			if err != nil {
				t.Fatal(err)
			}
			test := common.ExistingRule(file, TestKind, "greet_test")
			if test == nil {
				t.Fatalf("no greet_test in\n%s", merged)
			}
			if srcs, deps := test.AttrStrings("srcs"), test.AttrStrings("deps"); !slices.Equal(srcs, tc.srcs) || !slices.Equal(deps, tc.deps) {
				t.Errorf("srcs = %q, deps = %q, want %q and %q", srcs, deps, tc.srcs, tc.deps)
			}
			if library := common.ExistingRule(file, LibraryKind, "fakes"); strings.Contains(tc.build, LibraryKind) && library == nil {
				t.Errorf("the handwritten library is gone:\n%s", merged)
			}
		})
	}
}

func TestGenerateFlutter(t *testing.T) {
	result, errs := generate(t, map[string]string{
		"pubspec.yaml":         "name: app\ndependencies:\n  flutter:\n    sdk: flutter\ndev_dependencies:\n  flutter_test:\n    sdk: flutter\n",
		"lib/app.dart":         "import 'package:flutter/widgets.dart';\n",
		"bin/tool.dart":        "",
		"test/app_test.dart":   "import 'package:flutter_test/flutter_test.dart';\n",
		"test/other_test.dart": "",
	}, "")
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	want := []string{
		"flutter_library app main= srcs=lib/app.dart",
		"flutter_test app_test main=test/app_test.dart srcs=",
		"flutter_test other_test main=test/other_test.dart srcs=",
	}
	if got := summary(result); strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("got\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
}

func TestAFlutterMainWithoutAnApplicationIsNamed(t *testing.T) {
	const flutterPubspec = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n"
	unwritten := []common.BuildNotice{{Path: "pkg/greet/lib/main.dart", Message: "pkg/greet/lib/main.dart is in no flutter_application, and dx does not write one; add it by hand, with a flutter_web_app, flutter_android_app or flutter_ios_app that names it"}}
	for name, tc := range map[string]struct {
		pubspec, source, build string
		want                   []common.BuildNotice
	}{
		"no application":       {flutterPubspec, "lib/main.dart", "", unwritten},
		"an application":       {flutterPubspec, "lib/main.dart", "flutter_application(name = \"shop\", main = \"lib/main.dart\")\n", nil},
		"a Flutter library":    {flutterPubspec, "lib/app.dart", "", nil},
		"a plain Dart package": {"name: app\n", "lib/main.dart", "", nil},
	} {
		t.Run(name, func(t *testing.T) {
			common.TakeSkippedFiles()
			if _, errs := generate(t, map[string]string{"pubspec.yaml": tc.pubspec, tc.source: ""}, tc.build); len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			if got := common.TakeSkippedFiles(); !slices.Equal(got, tc.want) {
				t.Errorf("notices = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestAFlutterTestNamesItsPackage(t *testing.T) {
	const flutterPubspec = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\ndev_dependencies:\n  flutter_test:\n    sdk: flutter\n"
	for name, tc := range map[string]struct {
		build, metadata, pkg string
	}{
		"a new test":                        {"", "app", ":" + MetadataName},
		"a test compiled in an application": {"flutter_test(name = \"app_test\", application = \":shop\", main = \"test/app_test.dart\")\n", "", ""},
	} {
		t.Run(name, func(t *testing.T) {
			result, errs := generate(t, map[string]string{"pubspec.yaml": flutterPubspec, "test/app_test.dart": ""}, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			var metadata, pkg string
			for _, r := range result.Gen {
				switch r.Kind() {
				case MetadataKind:
					metadata = r.AttrString("package_name")
				case FlutterTestKind:
					pkg = r.AttrString("package")
				}
			}
			if metadata != tc.metadata || pkg != tc.pkg {
				t.Errorf("metadata %q, package %q, want %q and %q", metadata, pkg, tc.metadata, tc.pkg)
			}
		})
	}
}

func TestGenerateNoPubspec(t *testing.T) {
	result, errs := generate(t, map[string]string{"lib/a.dart": ""}, "")
	if len(result.Gen) != 0 || len(errs) != 0 {
		t.Errorf("got %v %v, want nothing", summary(result), errs)
	}
}

func TestGenerateErrors(t *testing.T) {
	for name, tc := range map[string]struct {
		files map[string]string
		build string
		want  string
	}{
		"undeclared":   {map[string]string{"pubspec.yaml": "name: greet\n", "lib/a.dart": "import 'package:collection/x.dart';\n"}, "", "does not declare"},
		"dev in lib":   {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import 'package:test/test.dart';\n"}, "", "does not declare"},
		"missing part": {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "part 'a.g.dart';\n"}, "", "hand-write the generator rule"},
		"nested build": {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "", "lib/sub/BUILD.bazel": "", "lib/sub/b.dart": ""}, "", "own BUILD file"},
		"bad scheme":   {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import 'https://x/y.dart';\n"}, "", "unsupported URI"},
		"no path":      {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import 'package:/x.dart';\n"}, "", "malformed URI"},
		"outside":      {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import '../../x.dart';\n"}, "", "leaves the package"},
		"missing file": {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import 'gone.dart';\n"}, "", "does not exist"},
		"syntax":       {map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "import ;;; @@\n"}, "", "lib/a.dart"},
		"bad pubspec":  {map[string]string{"pubspec.yaml": "version: 1\n", "lib/a.dart": ""}, "", "no name"},
	} {
		t.Run(name, func(t *testing.T) {
			_, errs := generate(t, tc.files, tc.build)
			if !strings.Contains(strings.Join(errs, "\n"), tc.want) {
				t.Errorf("errors = %v, want %q", errs, tc.want)
			}
		})
	}
}

func TestGenerateShipsRelativelyImportedPackageFiles(t *testing.T) {
	result, errs := generate(t, map[string]string{
		"pubspec.yaml":         pubspec,
		"lib/greet.dart":       "import '../tool/format.dart';\n",
		"lib/src/a.dart":       "",
		"tool/format.dart":     "import 'shared.dart';\n",
		"tool/shared.dart":     "",
		"tool/unused.dart":     "",
		"bin/greet.dart":       "import '../lib/src/a.dart';\nimport '../tool/shared.dart';\n",
		"test/greet_test.dart": "import '../bin/greet.dart';\n",
	}, "")
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	want := []string{
		"dart_binary greet_bin main=bin/greet.dart srcs=tool/shared.dart",
		"dart_library greet main= srcs=lib/greet.dart,lib/src/a.dart,tool/format.dart,tool/shared.dart",
		"dart_test greet_test main=test/greet_test.dart srcs=bin/greet.dart,tool/shared.dart",
	}
	if got := summary(result); strings.Join(got, "\n") != strings.Join(want, "\n") {
		t.Errorf("got\n%s\nwant\n%s", strings.Join(got, "\n"), strings.Join(want, "\n"))
	}
	for i, r := range result.Gen {
		if r.Kind() == MetadataKind || r.Kind() == LibraryKind {
			continue
		}
		if got := common.RefRoots(common.MustAs[common.RefImportSet](result.Imports[i]).Refs); strings.Join(got, ",") != "greet" {
			t.Errorf("%s imports %v, want the library that ships lib/src/a.dart", r.Name(), got)
		}
	}
}

func TestGenerateKeepsSourcesNextToADirectoryNamedBuild(t *testing.T) {
	result, errs := generate(t, map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "", "lib/sub/b.dart": "", "lib/sub/BUILD/notes.txt": ""}, "")
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	if got := summary(result); strings.Join(got, "\n") != "dart_library greet main= srcs=lib/a.dart,lib/sub/b.dart" {
		t.Errorf("got %v, want lib/sub in the library", got)
	}
}

func TestGenerateHonorsExcludedNestedPackage(t *testing.T) {
	files := map[string]string{
		"pubspec.yaml":        pubspec,
		"lib/a.dart":          "",
		"lib/sub/BUILD.bazel": "",
		"lib/sub/b.dart":      "",
	}
	result, errs := generate(t, files, "# gazelle:exclude lib/sub\n")
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	if got := summary(result); strings.Join(got, "\n") != "dart_library greet main= srcs=lib/a.dart" {
		t.Errorf("got %v, want the library without the excluded package", got)
	}
	files["lib/a.dart"] = "import 'sub/b.dart';\n"
	_, errs = generate(t, files, "# gazelle:exclude lib/sub\n")
	if msg := strings.Join(errs, "\n"); !strings.Contains(msg, "lib/sub, which has its own BUILD file") {
		t.Errorf("errors = %v, want the import into lib/sub named", errs)
	}
}

func TestGenerateTestMayUseDevDependency(t *testing.T) {
	_, errs := generate(t, map[string]string{"pubspec.yaml": pubspec, "test/a_test.dart": "import 'package:test/test.dart';\n"}, "")
	if len(errs) != 0 {
		t.Errorf("errors = %v", errs)
	}
}

func TestGenerateDeclaresPackageMetadata(t *testing.T) {
	result, errs := generate(t, map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": ""}, "")
	if len(errs) != 0 {
		t.Fatalf("errors = %v", errs)
	}
	f := rule.EmptyFile("BUILD.bazel", "pkg/greet")
	for _, r := range result.Gen {
		r.Insert(f)
	}
	for _, r := range result.Gen {
		if r.Kind() == LibraryKind {
			if got := r.AttrString("package"); got != ":"+MetadataName {
				t.Errorf("package = %q", got)
			}
			r.SetName("renamed")
			for _, metadata := range []string{":" + MetadataName, "//pkg/greet:" + MetadataName} {
				r.SetAttr("package", metadata)
				if got := packageName(r, f); got != "greet" {
					t.Errorf("package name through %q = %q, want greet", metadata, got)
				}
			}
			return
		}
	}
	t.Errorf("no library in %v", summary(result))
}

func TestALibraryOfAMappedMetadataRuleKeepsItsPackageName(t *testing.T) {
	const build = "dart_library(name = \"renamed\", package = \":metadata\")\n\nmy_metadata(name = \"metadata\", package_name = \"greet\")\n"
	f, err := rule.LoadData("BUILD.bazel", "pkg/greet", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	c := &config.Config{KindMap: map[string]config.MappedKind{
		MetadataKind: {FromKind: MetadataKind, KindName: "my_metadata", KindLoad: "//:defs.bzl"},
	}}
	specs := NewLanguage().Imports(c, f.Rules[0], f)
	if len(specs) != 1 || specs[0].Imp != "greet" {
		t.Errorf("imports = %v, want greet", specs)
	}
}

func TestGeneratePartFromGenrule(t *testing.T) {
	result, errs := generate(t, map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": "part 'a.g.dart';\n"},
		"genrule(name = \"gen\", outs = [\"lib/a.g.dart\"], cmd = \"touch $@\")\n")
	if len(errs) != 0 {
		t.Fatalf("errors = %v", errs)
	}
	if got := summary(result); len(got) != 1 || !strings.Contains(got[0], "lib/a.dart,lib/a.g.dart") {
		t.Errorf("got %v", got)
	}
}

func TestGenerateKeepsUserOwnedAttrs(t *testing.T) {
	result, _ := generate(t, map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": ""},
		"dart_package_metadata(name = \"pubspec-metadata\", package_name = \"greet\")\ndart_library(name = \"greet\", package = \":pubspec-metadata\", srcs = [\"lib/a.dart\"], data = [\"x\"], aspect_hints = [\"//:h\"])\n")
	for _, r := range result.Gen {
		if r.AttrStrings("data") != nil || r.AttrStrings("aspect_hints") != nil {
			t.Errorf("generation sets user-owned attributes on %s", r.Name())
		}
	}
	for _, attr := range []string{"data", "defines", "aspect_hints", "tags"} {
		for kind, info := range dartKinds {
			if info.MergeableAttrs[attr] {
				t.Errorf("%s merges %s, want it user-owned", kind, attr)
			}
		}
	}
}

func TestStaleSweep(t *testing.T) {
	result, _ := generate(t, map[string]string{"pubspec.yaml": pubspec, "lib/a.dart": ""},
		"dart_binary(name = \"old\", main = \"bin/old.dart\")\n")
	if len(result.Empty) != 1 || result.Empty[0].Name() != "old" {
		t.Errorf("empty = %v, want old", result.Empty)
	}
}

func linkTree(t *testing.T, files []string, links map[string]string) string {
	t.Helper()
	dir := t.TempDir()
	for _, f := range files {
		path := filepath.Join(dir, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	for name, target := range links {
		path := filepath.Join(dir, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		linktest.Link(t, filepath.FromSlash(target), path)
	}
	return dir
}

func TestDartFilesFollowsSymlinks(t *testing.T) {
	for name, tc := range map[string]struct {
		files []string
		links map[string]string
		want  []string
	}{
		"symlinked lib": {
			files: []string{"shared/lib/a.dart", "shared/lib/src/b.dart", "shared/lib/src/notes.txt"},
			links: map[string]string{"pkg/lib": "../shared/lib"},
			want:  []string{"lib/a.dart", "lib/src/b.dart"},
		},
		"symlinked subdir and file in lib": {
			files: []string{"pkg/lib/a.dart", "shared/src/b.dart", "shared/y.dart"},
			links: map[string]string{"pkg/lib/src": "../../shared/src", "pkg/lib/y.dart": "../../shared/y.dart"},
			want:  []string{"lib/a.dart", "lib/src/b.dart", "lib/y.dart"},
		},
		"symlink cycle": {
			files: []string{"pkg/lib/a.dart"},
			links: map[string]string{"pkg/lib/loop": ".."},
			want:  []string{"lib/a.dart"},
		},
	} {
		t.Run(name, func(t *testing.T) {
			root := linkTree(t, tc.files, tc.links)
			got, err := dartFiles(language.GenerateArgs{Config: &config.Config{RepoRoot: root}, Dir: filepath.Join(root, "pkg"), Rel: "pkg"}, "lib")
			if err != nil {
				t.Fatal(err)
			}
			if strings.Join(got, "\n") != strings.Join(tc.want, "\n") {
				t.Errorf("got %v, want %v", got, tc.want)
			}
		})
	}
}
