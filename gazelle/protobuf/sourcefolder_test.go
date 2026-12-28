package protobuf

import (
	"slices"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazel-contrib/bazel-gazelle/v2/label"
	"github.com/bazel-contrib/bazel-gazelle/v2/rule"
)

func TestPickSourceFolder(t *testing.T) {
	const from = "app/src/test/proto/order"
	for _, tc := range []struct {
		name      string
		providers []string
		want      []string
	}{
		{"own folder", []string{"", "app/src/main/proto", "app/src/test/proto"}, []string{"app/src/test/proto"}},
		{"main of the module", []string{"", "app/src/main/proto", "lib/src/main/proto"}, []string{"app/src/main/proto"}},
		{"root", []string{"", "lib/src/main/proto"}, []string{""}},
		{"two modules", []string{"lib/src/main/proto", "web/src/main/proto"}, nil},
		{"two folders of the module", []string{"", "app/src/main/proto", "app/src/main/protobuf"}, nil},
	} {
		t.Run(tc.name, func(t *testing.T) {
			var providers []label.Label
			for _, pkg := range tc.providers {
				providers = append(providers, label.New("", pkg, "lib"))
			}
			var got []string
			for _, chosen := range pickSourceFolder(label.New("", from, "order_proto"), providers, nil, nil) {
				got = append(got, chosen.Pkg)
			}
			if !slices.Equal(got, tc.want) {
				t.Errorf("chosen %q, want %q", got, tc.want)
			}
		})
	}
}

func TestImportPath(t *testing.T) {
	for strip, want := range map[string]string{
		"":         "api/v1/user.proto",
		"/":        "api/v1/user.proto",
		"/api":     "v1/user.proto",
		"/api/v1/": "user.proto",
		"v1":       "user.proto",
		"/apiary":  "api/v1/user.proto",
	} {
		r := rule.NewRule(LibraryKind, "user_proto")
		if strip != "" {
			r.SetAttr(common.StripImportPrefixAttr, strip)
		}
		if got := common.ImportPath(r, "api", "api/v1/user.proto"); got != want {
			t.Errorf("strip %q gives %q, want %q", strip, got, want)
		}
	}
}

func TestJavaClasses(t *testing.T) {
	for _, tc := range []struct {
		name, file, src string
		want            []string
	}{
		{"one class", "user_name.proto", "message User { message Part {} }\nenum Kind { A = 0; }", []string{"UserName"}},
		{"digit", "v1api.proto", "", []string{"V1Api"}},
		{"clash", "user.proto", "message Group { enum User { A = 0; } }", []string{"UserOuterClass"}},
		{"named", "user.proto", "option java_outer_classname = \"Users\";", []string{"Users"}},
		{"a class per type", "all.proto", "option java_multiple_files = true;\nmessage User { message Part {} }\nenum Kind { A = 0; }\nservice Api {}", []string{"All", "User", "UserOrBuilder", "Kind"}},
		{"edition 2023", "all.proto", "edition = \"2023\";\nmessage User {}", []string{"All"}},
		{"edition 2024", "all.proto", "edition = \"2024\";\nmessage User {}", []string{"AllProto", "User", "UserOrBuilder"}},
	} {
		if got := Parse([]byte(tc.src)).Java.classes("api/" + tc.file); !slices.Equal(got, tc.want) {
			t.Errorf("%s: classes = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestImportRoot(t *testing.T) {
	for _, tc := range []struct {
		name, pkg, written, want, refusal string
		files                             map[string]string
	}{
		{name: "no Buf config", pkg: "api/v1", want: "/"},
		{name: "module", pkg: "proto/v1", want: "/proto", files: map[string]string{"buf.yaml": "modules:\n  - path: proto\n"}},
		{name: "module of one folder", pkg: "lib/v1", want: "/lib", files: map[string]string{"lib/buf.yaml": "version: v1\n"}},
		{name: "outside the modules", pkg: "other", want: "/", files: map[string]string{"buf.yaml": "modules:\n  - path: proto\n"}},
		{name: "kept", pkg: "api/v1", written: "/api", want: "/api"},
		{name: "kept over Buf", pkg: "proto/api/v1", written: "/proto/api", want: "/proto/api", files: map[string]string{"buf.yaml": "modules:\n  - path: proto\n"}},
		{name: "written folder is gone", pkg: "api/v1", written: "/old", want: "/"},
		{name: "broken", pkg: "api", want: "/", files: map[string]string{"buf.yaml": "modules: {"}, refusal: "buf.yaml"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			lang := common.MustAs[*protoLang](NewLanguage())
			args := fixture.Args(t, tc.pkg, tc.files, nil)
			if got := lang.importRoot(args.Config, tc.pkg, tc.written); got != tc.want {
				t.Errorf("root = %q, want %q", got, tc.want)
			}
			var want []string
			if tc.refusal != "" {
				want = []string{tc.refusal}
			}
			fixture.WantRefusals(t, lang, want)
		})
	}
}
