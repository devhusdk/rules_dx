package restrictions

import (
	"encoding/json"
	"maps"
	"os"
	"path"
	"slices"
	"strconv"
	"strings"
	"testing"

	"github.com/bazelbuild/buildtools/build"
	"github.com/bazelbuild/rules_go/go/runfiles"
)

func namesAnOS(value string) bool {
	_, label, found := strings.Cut(value, "//")
	if !found {
		return false
	}
	pkg, name, _ := strings.Cut(label, ":")
	switch {
	case strings.HasPrefix(value, "@platforms//"):
		return pkg == "os" || name == "incompatible"
	case pkg == "core/env":
		return !strings.HasPrefix(name, "__")
	}
	return false
}

func restricts(expr build.Expr) bool {
	found := false
	build.Walk(expr, func(node build.Expr, _ []build.Expr) {
		switch node := node.(type) {
		case *build.StringExpr:
			found = found || namesAnOS(node.Value)
		case *build.CallExpr:
			if name, ok := node.X.(*build.Ident); ok && name.Name == "platform_constraints" {
				found = true
			}
		}
	})
	return found
}

func explains(node build.Expr) bool {
	comments := node.Comment()
	for _, comment := range slices.Concat(comments.Before, comments.Suffix, comments.After) {
		if strings.HasPrefix(comment.Token, "# Why:") {
			return true
		}
	}
	return false
}

func declaresToolchain(node build.Expr) bool {
	call, ok := node.(*build.CallExpr)
	if !ok {
		return false
	}
	switch rule := call.X.(type) {
	case *build.Ident:
		return rule.Name == "toolchain"
	case *build.DotExpr:
		return rule.Name == "toolchain"
	}
	return false
}

func unexplained(name, text string) ([]int, error) {
	file, err := build.Parse(name, []byte(text))
	if err != nil {
		return nil, err
	}
	var lines []int
	build.Walk(file, func(node build.Expr, stack []build.Expr) {
		assign, ok := node.(*build.AssignExpr)
		if !ok {
			return
		}
		target, ok := assign.LHS.(*build.Ident)
		if !ok || !restricts(assign.RHS) {
			return
		}
		topLevel := len(stack) == 1
		if target.Name != "target_compatible_with" && !(topLevel && strings.ToUpper(target.Name) == target.Name) {
			return
		}
		if slices.ContainsFunc(stack, declaresToolchain) || explains(assign) || slices.ContainsFunc(stack, explains) {
			return
		}
		start, _ := assign.Span()
		lines = append(lines, start.Line)
	})
	return lines, nil
}

func read(t *testing.T, key string) []byte {
	t.Helper()
	file, err := runfiles.Rlocation(os.Getenv(key))
	if err != nil {
		t.Fatal(err)
	}
	data, err := os.ReadFile(file)
	if err != nil {
		t.Fatal(err)
	}
	return data
}

func TestEveryPlatformRestrictionHasAReason(t *testing.T) {
	var sources map[string]string
	if err := json.Unmarshal(read(t, "DX_SOURCES_JSON"), &sources); err != nil {
		t.Fatal(err)
	}
	var baseline map[string]int
	if err := json.Unmarshal(read(t, "BASELINE"), &baseline); err != nil {
		t.Fatal(err)
	}

	found := map[string][]string{}
	for _, name := range slices.Sorted(maps.Keys(sources)) {
		lines, err := unexplained(name, sources[name])
		if err != nil {
			t.Fatal(err)
		}
		for _, line := range lines {
			pkg := path.Dir(name)
			found[pkg] = append(found[pkg], name+":"+strconv.Itoa(line))
		}
	}

	for _, pkg := range slices.Sorted(maps.Keys(found)) {
		if len(found[pkg]) > baseline[pkg] {
			t.Errorf("%s has %d restrictions with no reason and may have %d: run the new one on every platform, or say why it cannot in a `# Why:` comment above it: %s", pkg, len(found[pkg]), baseline[pkg], strings.Join(found[pkg], ", "))
		}
	}
	for _, pkg := range slices.Sorted(maps.Keys(baseline)) {
		if left := len(found[pkg]); left < baseline[pkg] {
			t.Logf("%s is down to %d restrictions with no reason: tools/ci/restrictions/baseline.json may say %d", pkg, left, left)
		}
	}
}

func TestUnexplained(t *testing.T) {
	cases := []struct {
		name string
		text string
		want []int
	}{
		{"label", `x(target_compatible_with = ["@platforms//os:linux"])`, []int{1}},
		{"incompatible", `x(target_compatible_with = select({"//a:b": [], "//conditions:default": ["@platforms//:incompatible"]}))`, []int{1}},
		{"env", `x(target_compatible_with = only_on(["//core/env:linux_x86_64"]))`, []int{1}},
		{"visibility", `_VIS = ["//core/env:__subpackages__", "//core/env:__pkg__"]`, nil},
		{"helper", `x(target_compatible_with = platform_constraints("linux_x86_64"))`, []int{1}},
		{"toolchain", `toolchain(target_compatible_with = platform_constraints("linux_x86_64"))`, nil},
		{"native toolchain", `native.toolchain(target_compatible_with = ["@platforms//os:linux"])`, nil},
		{"toolchain prefix", `toolchain_test(target_compatible_with = ["@platforms//os:linux"])`, []int{1}},
		{"constant", "_LINUX = [\"@platforms//os:linux\"]\nx(target_compatible_with = _LINUX)", []int{1}},
		{"explained constant", "# Why: ELF only.\n_LINUX = [\"@platforms//os:linux\"]", nil},
		{"explained attribute", "x(\n    name = \"a\",\n    # Why: ELF only.\n    target_compatible_with = [\"@platforms//os:linux\"],\n)", nil},
		{"explained call", "# Why: ELF only.\nx(target_compatible_with = [\"@platforms//os:linux\"])", nil},
		{"explained suffix", `x(target_compatible_with = ["@platforms//os:linux"])  # Why: ELF only.`, nil},
		{"derived", `x(target_compatible_with = HASKELL_COMPATIBLE_WITH)`, nil},
		{"other attribute", `x(srcs = ["@platforms//os:linux"])`, nil},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			got, err := unexplained("BUILD.bazel", c.text)
			if err != nil {
				t.Fatal(err)
			}
			if !slices.Equal(got, c.want) {
				t.Errorf("got %v, want %v", got, c.want)
			}
		})
	}
}
