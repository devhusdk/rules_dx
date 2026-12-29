package common

import (
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/rule"
)

func TestDepsOfARemovedRuleAreDropped(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`x_library(
    name = "gone",
    srcs = ["gone.x"],
)

x_library(
    name = "written",
    srcs = ["written.x"],  # keep
)

x_library(
    name = "renewed",
    srcs = ["renewed.x"],
)

x_library(
    name = "user",
    deps = [
        ":gone",
        "//pkg:written",
        ":renewed",
        ":gone",  # keep
        "//other:gone",
    ],
)
`))
	if err != nil {
		t.Fatal(err)
	}
	c := &config.Config{Exts: map[string]any{buildGraphKey: newBuildGraph()}}
	kinds := map[string]rule.KindInfo{"x_library": {NonEmptyAttrs: map[string]bool{"srcs": true}, MergeableAttrs: map[string]bool{"srcs": true}}}
	empty := []*rule.Rule{rule.NewRule("x_library", "gone"), rule.NewRule("x_library", "written"), rule.NewRule("x_library", "renewed")}
	MarkRemoved(language.GenerateArgs{Config: c, File: file, Rel: "pkg"}, kinds, empty, []*rule.Rule{rule.NewRule("x_library", "renewed")})
	got := buildGraphOf(c).removedDeps(label.New("", "pkg", "user"), file.Rules[3].Attr("deps"))
	if want := []string{":gone"}; !slices.Equal(got, want) {
		t.Errorf("removed deps = %q, want %q", got, want)
	}
}

func TestAListOfOnlyDeletedFilesIsRemoved(t *testing.T) {
	file, err := rule.LoadData("BUILD.bazel", "pkg", []byte(`x_library(
    name = "lost",
    data = ["gone.css"],
)

x_library(
    name = "kept",
    data = ["gone.css"],  # keep
)

x_library(
    name = "labelled",
    data = [":other"],
)
`))
	if err != nil {
		t.Fatal(err)
	}
	args := language.GenerateArgs{Config: &config.Config{}, Dir: t.TempDir(), File: file, Rel: "pkg"}
	entries := NewEntries(args, map[string]rule.KindInfo{"x_library": {}})
	for name, want := range map[string]bool{"lost": false, "kept": true, "labelled": true} {
		existing := file.Rules[slices.IndexFunc(file.Rules, func(r *rule.Rule) bool { return r.Name() == name })]
		entries.Set(existing, "data", nil, OwnsFileRef(nil))
		if got := existing.Attr("data") != nil; got != want {
			t.Errorf("%s has data = %t, want %t", name, got, want)
		}
	}
}
