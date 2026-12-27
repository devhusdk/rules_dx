package protobuf

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestDirTargetName(t *testing.T) {
	got, err := DirTargetName("api/v1")
	if err != nil || got != "v1_proto" {
		t.Errorf("DirTargetName = %q, %v, want v1_proto", got, err)
	}
}

func TestWellKnownLabel(t *testing.T) {
	for _, tc := range []struct{ apparent, imp, want string }{
		{"", "google/protobuf/timestamp.proto", "@protobuf//:timestamp_proto"},
		{"com_google_protobuf", "google/protobuf/timestamp.proto", "@com_google_protobuf//:timestamp_proto"},
		{"", "google/protobuf/compiler/plugin.proto", ""},
		{"", "google/api/annotations.proto", ""},
		{"", "pkg/x.proto", ""},
	} {
		c := &config.Config{ModuleToApparentName: func(string) string { return tc.apparent }}
		got, ok := WellKnownLabel(c, tc.imp)
		if ok != (tc.want != "") || ok && got.String() != tc.want {
			t.Errorf("WellKnownLabel(%q) with protobuf as %q = %v, %v, want %q", tc.imp, tc.apparent, got, ok, tc.want)
		}
	}
}
