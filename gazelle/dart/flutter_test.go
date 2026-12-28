package dart

import (
	"slices"
	"strings"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"

	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
	"github.com/bazelbuild/bazel-gazelle/language"
)

const flutterPubspec = "name: shop\ndependencies:\n  flutter:\n    sdk: flutter\n"

func printed(rules []*rule.Rule, kinds ...string) string {
	file := rule.EmptyFile("BUILD.bazel", "")
	for _, r := range rules {
		if slices.Contains(kinds, r.Kind()) {
			r.Insert(file)
		}
	}
	return strings.TrimSpace(string(file.Format()))
}

func removed(result language.GenerateResult) []string {
	var out []string
	for _, r := range result.Empty {
		out = append(out, r.Kind()+" "+r.Name())
	}
	slices.Sort(out)
	return out
}

func TestTheFlutterApplicationIsWritten(t *testing.T) {
	const app = `flutter_app(
    name = "shop_app",
    main = "lib/main.dart",
    package = ":pubspec-metadata",
)`
	const web = `flutter_web_app(
    name = "shop_web",
    app = ":shop_app",
)`
	for name, tc := range map[string]struct {
		files   []string
		build   string
		want    string
		removed []string
		notice  string
	}{
		"a main file":              {files: []string{"lib/main.dart"}, want: app},
		"a web page":               {files: []string{"lib/main.dart", "web/index.html"}, want: app + "\n\n" + web},
		"no main file":             {files: []string{"lib/shop.dart", "web/index.html"}},
		"an application by hand":   {files: []string{"lib/main.dart", "web/index.html"}, build: `flutter_app(name = "store", main = "lib/main.dart")`},
		"a web build by hand":      {files: []string{"lib/main.dart", "web/index.html"}, build: `flutter_web_app(name = "site", app = ":shop_app")`, want: app},
		"a taken name":             {files: []string{"lib/main.dart"}, build: `filegroup(name = "shop_app")`, notice: "the name shop_app is taken"},
		"an Android folder":        {files: []string{"lib/main.dart", "android/app/build.gradle"}, want: app, notice: "add a flutter_android_app that names :shop_app"},
		"an Android app by hand":   {files: []string{"lib/main.dart", "android/app/build.gradle"}, build: `flutter_android_app(name = "phone", app = ":shop_app")`, want: app},
		"a main file that is gone": {files: []string{"lib/shop.dart"}, build: app + "\n" + web, removed: []string{"flutter_app shop_app", "flutter_web_app shop_web"}},
		"a web page that is gone":  {files: []string{"lib/main.dart"}, build: app + "\n" + web, want: app, removed: []string{"flutter_web_app shop_web"}},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{"pubspec.yaml": flutterPubspec}
			for _, file := range tc.files {
				files[file] = ""
			}
			common.TakeSkippedFiles()
			result, errs := generate(t, files, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			if got := printed(result.Gen, appKind, webAppKind); got != tc.want {
				t.Errorf("got\n%s\nwant\n%s", got, tc.want)
			}
			if got := removed(result); !slices.Equal(got, tc.removed) {
				t.Errorf("removed = %q, want %q", got, tc.removed)
			}
			checkNotice(t, tc.notice)
		})
	}
}

func TestTheFlutterApplicationDependsOnWhatItUses(t *testing.T) {
	const (
		main     = "import 'package:flutter/widgets.dart';\n"
		material = "flutter:\n  uses-material-design: true\n"
		assets   = "flutter:\n  assets: [data/items.json]\n"
	)
	for name, tc := range map[string]struct {
		pubspec string
		main    string
		build   string
		want    []string
	}{
		"only a main file":              {main: main, want: []string{"flutter"}},
		"another file of the package":   {main: main + "import 'home.dart';\n", want: []string{"flutter", "shop"}},
		"another file by package":       {main: main + "import 'package:shop/home.dart';\n", want: []string{"flutter", "shop"}},
		"icons":                         {pubspec: "  cupertino_icons: any\n" + material, main: main, want: []string{"cupertino_icons", "flutter", "material_icons"}},
		"icons that the library brings": {pubspec: material, main: main + "import 'home.dart';\n", want: []string{"flutter", "shop"}},
		"assets":                        {pubspec: assets, main: main, want: []string{"flutter", "shop"}},
		"assets of a library by hand":   {main: main, build: `flutter_library(name = "core", srcs = ["lib/main.dart"], assets = ["data/items.json"])`, want: []string{"flutter", "shop"}},
		"assets of another library":     {main: main, build: `flutter_library(name = "data", assets = ["data/items.json"])`, want: []string{"flutter"}},
	} {
		t.Run(name, func(t *testing.T) {
			common.TakeSkippedFiles()
			result, errs := generate(t, map[string]string{"pubspec.yaml": flutterPubspec + tc.pubspec, "lib/main.dart": tc.main, "lib/home.dart": "", "data/items.json": ""}, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			var got []string
			for i, r := range result.Gen {
				if r.Kind() == appKind {
					refs, _ := common.UnwrapRefImportSet(result.Imports[i])
					got = common.RefRoots(refs)
				}
			}
			slices.Sort(got)
			if !slices.Equal(got, tc.want) {
				t.Errorf("imports = %q, want %q", got, tc.want)
			}
		})
	}
}

func TestAFlutterTestDependsOnWhatRunsIt(t *testing.T) {
	const (
		empty    = "void main() {}\n"
		runner   = "dev_dependencies:\n  flutter_test:\n    sdk: flutter\n"
		imported = "import 'package:flutter_test/flutter_test.dart';\n"
	)
	for name, tc := range map[string]struct {
		pubspec string
		test    string
		want    []string
	}{
		"a test that imports nothing":     {pubspec: runner, test: empty, want: []string{"flutter_test"}},
		"a test that imports it":          {pubspec: runner, test: imported + empty, want: []string{"flutter_test"}},
		"a test that imports another":     {pubspec: runner + "  test: any\n", test: "import 'package:test/test.dart';\n" + empty, want: []string{"flutter_test", "test"}},
		"a pubspec that does not name it": {pubspec: "dev_dependencies:\n  test: any\n", test: "import 'package:test/test.dart';\n" + empty, want: []string{"test"}},
	} {
		t.Run(name, func(t *testing.T) {
			result, errs := generate(t, map[string]string{"pubspec.yaml": flutterPubspec + tc.pubspec, "test/shop_test.dart": tc.test}, "")
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			var got []string
			for i, r := range result.Gen {
				if r.Kind() == FlutterTestKind {
					refs, _ := common.UnwrapRefImportSet(result.Imports[i])
					got = common.RefRoots(refs)
				}
			}
			slices.Sort(got)
			got = slices.Compact(got)
			if !slices.Equal(got, tc.want) {
				t.Errorf("imports = %q, want %q", got, tc.want)
			}
		})
	}
}

func checkNotice(t *testing.T, want string) {
	t.Helper()
	var messages []string
	for _, notice := range common.TakeSkippedFiles() {
		messages = append(messages, notice.Message)
	}
	switch {
	case want == "" && len(messages) > 0:
		t.Errorf("notices = %q, want none", messages)
	case want != "" && !slices.ContainsFunc(messages, func(message string) bool { return strings.Contains(message, want) }):
		t.Errorf("notices = %q, want %q", messages, want)
	}
}

func TestTheFlutterLibraryShipsWhatThePubspecNames(t *testing.T) {
	for name, tc := range map[string]struct {
		flutter string
		files   []string
		build   string
		assets  []string
		shaders []string
		notice  string
	}{
		"a file":                    {flutter: "assets: [data/items.json]", files: []string{"data/items.json", "data/other.json"}, assets: []string{"data/items.json"}},
		"a folder":                  {flutter: "assets: [data/]", files: []string{"data/items.json", "data/other.json", "data/deep/more.json"}, assets: []string{"data/items.json", "data/other.json"}},
		"sizes of an image":         {flutter: "assets: [images/logo.png]", files: []string{"images/logo.png", "images/2.0x/logo.png", "images/3x/logo.png", "images/2.0x/other.png"}, assets: []string{"images/2.0x/logo.png", "images/3x/logo.png", "images/logo.png"}},
		"an escaped name":           {flutter: "assets: [data/a%20b.json]", files: []string{"data/a b.json"}, assets: []string{"data/a b.json"}},
		"a shader":                  {flutter: "shaders: [shaders/wave.frag]", files: []string{"shaders/wave.frag"}, shaders: []string{"shaders/wave.frag"}},
		"a missing file":            {flutter: "assets: [data/items.json]", notice: "names the asset data/items.json, which is not a file of this package"},
		"a missing folder":          {flutter: "assets: [data/]", notice: "names the asset folder data/, which holds no file"},
		"a file of some builds":     {flutter: "assets: [{path: data/items.json, flavors: [paid]}]", files: []string{"data/items.json"}, notice: "limits the asset data/items.json to some builds"},
		"a folder with a BUILD":     {flutter: "assets: [data/]", files: []string{"data/items.json", "data/BUILD.bazel"}, notice: "a folder with its own BUILD file"},
		"a file another rule ships": {flutter: "assets: [data/items.json]", files: []string{"data/items.json"}, build: `flutter_library(name = "data", assets = ["data/items.json"])`},
		"a label by hand":           {flutter: "assets: [data/items.json]", files: []string{"data/items.json"}, build: `flutter_library(name = "shop", assets = ["data/old.json", "//data:made"])`, assets: []string{"//data:made", "data/items.json"}},
		"a file by hand":            {files: []string{"data/items.json"}, build: `flutter_library(name = "shop", assets = ["data/items.json", "data/old.json"])`, assets: []string{"data/items.json"}},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{"pubspec.yaml": flutterPubspec + "flutter:\n  " + tc.flutter + "\n", "lib/shop.dart": ""}
			for _, file := range tc.files {
				files[file] = ""
			}
			common.TakeSkippedFiles()
			result, errs := generate(t, files, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			library := generated(result, FlutterLibraryKind, "shop")
			if library == nil {
				t.Fatal("no library")
			}
			if assets, shaders := library.AttrStrings("assets"), library.AttrStrings("shaders"); !slices.Equal(assets, tc.assets) || !slices.Equal(shaders, tc.shaders) {
				t.Errorf("assets = %q, shaders = %q, want %q and %q", assets, shaders, tc.assets, tc.shaders)
			}
			checkNotice(t, tc.notice)
		})
	}
}

func TestAnAssetFolderThatCannotBeReadFails(t *testing.T) {
	folder := strings.Repeat("a", 300)
	_, errs := generate(t, map[string]string{"pubspec.yaml": flutterPubspec + "flutter:\n  assets: [" + folder + "/]\n", "lib/shop.dart": ""}, "")
	if len(errs) != 1 || !strings.Contains(errs[0], "read "+folder) {
		t.Fatalf("errors = %q", errs)
	}
}

func generated(result language.GenerateResult, kind, name string) *rule.Rule {
	for _, r := range result.Gen {
		if r.Kind() == kind && r.Name() == name {
			return r
		}
	}
	return nil
}

func TestAGlobOfAssetsIsKept(t *testing.T) {
	const build = `flutter_library(
    name = "shop",
    srcs = ["lib/shop.dart"],
    assets = glob(["data/**"]),
)`
	result, errs := generate(t, map[string]string{"pubspec.yaml": flutterPubspec + "flutter:\n  assets: [data/items.json]\n", "lib/shop.dart": "", "data/items.json": ""}, build)
	if len(errs) > 0 {
		t.Fatalf("errors: %v", errs)
	}
	file, err := rule.LoadData("BUILD.bazel", "pkg/greet", []byte(build))
	if err != nil {
		t.Fatal(err)
	}
	rule.MergeRules(generated(result, FlutterLibraryKind, "shop"), file.Rules[0], flutterLibraryKind().MergeableAttrs, "BUILD.bazel")
	if merged := string(file.Format()); !strings.Contains(merged, `assets = glob(["data/**"])`) {
		t.Errorf("the glob is gone:\n%s", merged)
	}
}

func TestTheFontsOfThePubspecAreWritten(t *testing.T) {
	const family = "flutter:\n  fonts:\n    - family: Square Mono\n      fonts:\n"
	const plain = `flutter_font_family(
    name = "square_mono_fonts",
    family = "Square Mono",
    fonts = ["fonts/Square.ttf"],
)`
	const styled = `flutter_font(
    name = "square_bold_font",
    src = "fonts/Square-Bold.ttf",
    style = "italic",
    weight = 700,
)

flutter_font_family(
    name = "square_mono_fonts",
    family = "Square Mono",
    fonts = [":square_bold_font"],
)`
	for name, tc := range map[string]struct {
		pubspec string
		files   []string
		build   string
		want    string
		fonts   []string
		removed []string
	}{
		"a plain font":        {pubspec: family + "        - asset: fonts/Square.ttf\n", files: []string{"fonts/Square.ttf"}, want: plain, fonts: []string{":square_mono_fonts"}},
		"a weight and style":  {pubspec: family + "        - {asset: fonts/Square-Bold.ttf, weight: 700, style: italic}\n", files: []string{"fonts/Square-Bold.ttf"}, want: styled, fonts: []string{":square_mono_fonts"}},
		"one file, two uses":  {pubspec: family + "        - {asset: fonts/S.ttf, weight: 400}\n        - {asset: fonts/S.ttf, weight: 700}\n", files: []string{"fonts/S.ttf"}, fonts: []string{":square_mono_fonts"}},
		"a renamed family":    {pubspec: family + "        - asset: fonts/Square.ttf\n", files: []string{"fonts/Square.ttf"}, build: strings.ReplaceAll(plain, "square_mono_fonts", "mono"), want: strings.ReplaceAll(plain, "square_mono_fonts", "mono"), fonts: []string{":mono"}},
		"fonts that are gone": {build: styled + "\nflutter_library(name = \"shop\", fonts = [\":square_mono_fonts\"])", removed: []string{"flutter_font square_bold_font", "flutter_font_family square_mono_fonts"}},
	} {
		t.Run(name, func(t *testing.T) {
			files := map[string]string{"pubspec.yaml": flutterPubspec + tc.pubspec, "lib/shop.dart": ""}
			for _, file := range tc.files {
				files[file] = ""
			}
			result, errs := generate(t, files, tc.build)
			if len(errs) > 0 {
				t.Fatalf("errors: %v", errs)
			}
			got := printed(result.Gen, fontKind, fontFamilyKind)
			if tc.want != "" && got != tc.want {
				t.Errorf("got\n%s\nwant\n%s", got, tc.want)
			}
			seen := map[string]bool{}
			for _, r := range result.Gen {
				if seen[r.Name()] {
					t.Errorf("two targets are named %s", r.Name())
				}
				seen[r.Name()] = true
			}
			if fonts := generated(result, FlutterLibraryKind, "shop").AttrStrings("fonts"); !slices.Equal(fonts, tc.fonts) {
				t.Errorf("fonts = %q, want %q", fonts, tc.fonts)
			}
			if got := removed(result); !slices.Equal(got, tc.removed) {
				t.Errorf("removed = %q, want %q", got, tc.removed)
			}
		})
	}
}
