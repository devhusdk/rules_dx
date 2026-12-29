package python

import (
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
)

func TestIsTestFile(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"tests/test_helper.py", true},
		{"tests/unit/test_x.py", true},
		{"pkg/tests/test_x.py", true},
		{"test_helper.py", false},
		{"test/test_x.py", false},
		{"tests/helper.py", false},
		{"tests/helper_test.py", false},
		{"tests/test_x.pyi", false},
		{"tests/conftest.py", false},
		{"helper_test.py", false},
	}
	for _, tc := range cases {
		if got := IsTestFile(tc.name); got != tc.want {
			t.Errorf("IsTestFile(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestMisnamedTest(t *testing.T) {
	const function, class = "def test_a(): pass\n", "import unittest\nclass A(unittest.TestCase):\n    def test_a(self): pass\n"
	for _, tc := range []struct {
		name, content string
		want          bool
	}{
		{"test_x.py", function, true},
		{"x_test.py", class, true},
		{"tests/x_test.py", function, true},
		{"pkg/tests.py", "import pytest\n" + function, true},
		{"test.py", class, true},
		{"testx.py", class, true},
		{"x_test.py", "if __name__ == '__main__':\n    check()\n", true},
		{"tests/test_x.py", function, false},
		{"load_test.py", "def build(): pass\n", false},
		{"test_helpers.py", "def build(): pass\n", false},
		{"testutils.py", function, false},
		{"tests.py", function, false},
		{"checks.py", class, false},
		{"test_x.pyi", function, false},
	} {
		if got := misnamedTest(tc.name, ParseModule([]byte(tc.content))); got != tc.want {
			t.Errorf("misnamedTest(%q, %q) = %v, want %v", tc.name, tc.content, got, tc.want)
		}
	}
}

func TestTestMove(t *testing.T) {
	for _, tc := range []struct{ file, project, want string }{
		{"src/demo/core_test.py", "", "mkdir -p tests && git mv src/demo/core_test.py tests/test_core.py"},
		{"libs/a/src/a/test_core.py", "libs/a", "mkdir -p libs/a/tests && git mv libs/a/src/a/test_core.py libs/a/tests/test_core.py"},
		{"libs/a/tests/core_test.py", "libs/a", "git mv libs/a/tests/core_test.py libs/a/tests/test_core.py"},
		{"app/views/tests.py", "", "mkdir -p tests && git mv app/views/tests.py tests/test_views.py"},
		{"test.py", "", "mkdir -p tests && git mv test.py tests/test_main.py"},
	} {
		if got := testMove(&config.Config{RepoRoot: t.TempDir()}, tc.file, tc.project); got != tc.want {
			t.Errorf("testMove(%q, %q) = %q, want %q", tc.file, tc.project, got, tc.want)
		}
	}
}

func TestTargetName(t *testing.T) {
	cases := []struct {
		name string
		want string
	}{
		{"demo.py", "demo"},
		{"pkg/my-mod.py", "my_mod"},
		{"helper_test.py", "helper_test"},
		{"stub.pyi", "stub"},
		{"plain", "plain"},
		{"_utils.py", "_utils"},
		{"_test.py", "_test"},
		{"__init__.py", "__init__"},
		{"данные.py", "данные"},
		{"工具_util.py", "工具_util"},
	}
	for _, tc := range cases {
		if got, err := TargetName(tc.name); err != nil || got != tc.want {
			t.Errorf("TargetName(%q) = %q, %v; want %q", tc.name, got, err, tc.want)
		}
	}
	if _, err := TargetName("---.py"); err == nil {
		t.Error("TargetName(---.py) succeeded, want error")
	}
}

func TestModuleName(t *testing.T) {
	cases := []struct {
		name string
		want string
	}{
		{"demo.py", "demo"},
		{"pkg/my-mod.py", "my-mod"},
		{"stub.pyi", "stub"},
		{"plain", "plain"},
		{"archive.tar.gz", "archive.tar.gz"},
	}
	for _, tc := range cases {
		if got := ModuleName(tc.name); got != tc.want {
			t.Errorf("ModuleName(%q) = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestIsConftest(t *testing.T) {
	for name, want := range map[string]bool{"conftest.py": true, "a/conftest.py": true, "conftest.pyi": false, "my_conftest.py": false} {
		if got := IsConftest(name); got != want {
			t.Errorf("IsConftest(%q) = %v, want %v", name, got, want)
		}
	}
}
