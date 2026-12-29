package common

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestFreeTargetNeverRepeatsATarget(t *testing.T) {
	c := &config.Config{RepoRoot: t.TempDir()}
	for _, tc := range []struct{ file, target, want string }{
		{"a/views/test_foo.py", "tests/test_foo.py", "tests/test_foo.py"},
		{"a/views/test_foo.py", "tests/test_foo.py", "tests/test_foo.py"},
		{"a/my-models/foo_test.py", "tests/test_foo.py", "tests/test_my_models_foo.py"},
		{"b/my-models/foo_test.py", "tests/test_foo.py", "tests/test_b_my_models_foo.py"},
		{"web/foo.spec.ts", "web/foo.test.ts", "web/foo.test.ts"},
		{"web/foo_test.ts", "web/foo.test.ts", "web/web_foo.test.ts"},
		{"foo.spec.ts", "web/foo.test.ts", "web/2_foo.test.ts"},
	} {
		if got := FreeTarget(c, tc.file, tc.target); got != tc.want {
			t.Errorf("FreeTarget(%q, %q) = %q, want %q", tc.file, tc.target, got, tc.want)
		}
	}
}
