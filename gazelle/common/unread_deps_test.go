package common

import (
	"slices"
	"testing"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestResolveSingleKeepsOrReportsHandWrittenDeps(t *testing.T) {
	for _, tc := range []struct {
		name    string
		derives bool
		written string
		kind    string
		kept    bool
		noticed bool
	}{
		{name: "a C library", written: "//native:c", kind: "cc_library", kept: true},
		{name: "a C shared library", written: "//native:so", kind: "cc_shared_library", kept: true},
		{name: "a C import", written: "//native:a", kind: "cc_import", kept: true},
		{name: "a C library the language derives", derives: true, written: "//native:c", kind: "cc_library"},
		{name: "an external label", written: "@ext//:x", noticed: true},
		{name: "an external label dx writes itself", written: "@tool//:x"},
		{name: "a package nobody read", written: "//unread:y", noticed: true},
		{name: "a package that is gone", written: "//gone:y"},
		{name: "a known library nothing imports", written: "//native:dot", kind: dotKind},
	} {
		t.Run(tc.name, func(t *testing.T) {
			TakeDepNotices()
			root := t.TempDir()
			dotFile(t, root, "unread/BUILD.bazel", "")
			cfg := resolveConfig(t, root, "")
			from := label.New("", "app", "app")
			graph := newBuildGraph()
			cfg.Exts[buildGraphKey] = graph
			if tc.kind != "" {
				graph.kinds[CanonicalLabel(from, tc.written)] = tc.kind
			}
			old := rule.NewRule(dotKind, "app")
			r := rule.NewRule(dotKind, "app")
			r.SetPrivateAttr(writtenKey, old)
			r.SetPrivateAttr(dependedKey, dependedValues{"deps": {CanonicalLabel(from, tc.written): tc.written}})
			ResolveSingle(cfg, resolverIndex(newExternalDotLang()), r, WrapImportSet(nil), from, ResolveSpec{
				LanguageName:      dotLanguage,
				WantKind:          dotKind,
				Attr:              "deps",
				DerivesNativeDeps: tc.derives,
				Derives:           func(dep label.Label) bool { return dep.Repo == "tool" },
				Unwrap:            UnwrapImportSet,
				MarkUsed:          func(string) bool { return false },
			})
			if got := slices.Contains(r.AttrStrings("deps"), tc.written); got != tc.kept {
				t.Errorf("deps = %q, want kept %t", r.AttrStrings("deps"), tc.kept)
			}
			notices := TakeDepNotices()
			if (len(notices) > 0) != tc.noticed {
				t.Errorf("notices = %v, want noticed %t", notices, tc.noticed)
			}
		})
	}
}
