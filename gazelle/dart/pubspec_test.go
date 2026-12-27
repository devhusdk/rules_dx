package dart

import (
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"
)

func keys(m map[string]bool) []string {
	return slices.Sorted(maps.Keys(m))
}

func TestParsePubspec(t *testing.T) {
	p, err := ParsePubspec([]byte(`name: demo # comment
version: 1.0.0
resolution: workspace
environment:
  sdk: ^3.5.0
dependencies:
  collection: ^1.19.0
  local:
    path: ../local
  flutter: {sdk: flutter}
dev_dependencies:
  test: ^1.25.0
workspace:
  - packages/a
  - "packages/b"
`))
	if err != nil {
		t.Fatal(err)
	}
	if p.Name != "demo" {
		t.Errorf("got %+v", p)
	}
	if got := keys(p.Deps); !reflect.DeepEqual(got, []string{"collection", "flutter", "local"}) {
		t.Errorf("deps = %v", got)
	}
	if got := keys(p.DevDeps); !reflect.DeepEqual(got, []string{"test"}) {
		t.Errorf("dev deps = %v", got)
	}
}

func TestAFlutterPackageDependsOnTheSDK(t *testing.T) {
	for name, tc := range map[string]struct {
		source string
		want   bool
	}{
		"block":           {"dependencies:\n  flutter:\n    sdk: flutter\n", true},
		"inline":          {"dependencies:\n  flutter: {sdk: flutter}\n", true},
		"another version": {"dependencies:\n  flutter: ^1.0.0\n", false},
		"development":     {"dev_dependencies:\n  flutter:\n    sdk: flutter\n", false},
		"nothing":         {"dependencies:\n", false},
	} {
		t.Run(name, func(t *testing.T) {
			p, err := ParsePubspec([]byte("name: demo\n" + tc.source))
			if err != nil {
				t.Fatal(err)
			}
			if p.Flutter != tc.want {
				t.Errorf("Flutter = %t, want %t", p.Flutter, tc.want)
			}
		})
	}
}

func TestParsePubspecBundle(t *testing.T) {
	p, err := ParsePubspec([]byte(`name: demo
flutter:
  uses-material-design: true
  assets:
    - images/
    - path: images/logo.png
    - path: images/paid.png
      flavors: [paid]
  shaders:
    - shaders/wave.frag
  fonts:
    - family: Square
      fonts:
        - asset: fonts/Square.ttf
        - asset: fonts/Square-Bold.ttf
          weight: 700
          style: italic
`))
	if err != nil {
		t.Fatal(err)
	}
	want := Bundle{
		Material: true,
		Assets:   []BundledFile{{Path: "images/"}, {Path: "images/logo.png"}, {Path: "images/paid.png", Limited: true}},
		Shaders:  []BundledFile{{Path: "shaders/wave.frag"}},
		Families: []FontFamily{{Name: "Square", Fonts: []Font{{Asset: "fonts/Square.ttf"}, {Asset: "fonts/Square-Bold.ttf", Weight: 700, Style: "italic"}}}},
	}
	if !reflect.DeepEqual(p.Bundle, want) {
		t.Errorf("bundle = %+v, want %+v", p.Bundle, want)
	}
}

func TestParsePubspecRejects(t *testing.T) {
	for name, tc := range map[string]struct{ src, want string }{
		"no name":              {"version: 1.0.0\n", "has no name"},
		"bad name":             {"name: Bad-Name\n", `"Bad-Name" is not a valid pub package name`},
		"reserved":             {"name: class\n", `"class" is a Dart reserved word`},
		"leading digit":        {"name: 1abc\n", `"1abc" is not a valid pub package name`},
		"scalar deps":          {"name: a\ndependencies: foo\n", "line 2: dependencies must map package names to versions"},
		"list deps":            {"name: a\ndev_dependencies:\n- foo\n", "line 3: dev_dependencies must map package names to versions"},
		"tab indentation":      {"name: a\ndependencies:\n\tfoo: any\n", "cannot start any token"},
		"line without a colon": {"name: a\nversion\n", "could not find expected"},
	} {
		t.Run(name, func(t *testing.T) {
			_, err := ParsePubspec([]byte(tc.src))
			if err == nil || !strings.Contains(err.Error(), tc.want) {
				t.Errorf("error = %v, want %q", err, tc.want)
			}
		})
	}
}
