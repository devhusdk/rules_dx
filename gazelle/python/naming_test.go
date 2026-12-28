package python

import "testing"

func TestIsTestFile(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"helper_test.py", true},
		{"pkg/helper_test.py", true},
		{"helper.py", false},
		{"test_helper.py", false},
		{"pkg/test_x.py", false},
		{"test_x.pyi", false},
		{"conftest.py", false},
		{"tests/helper.py", false},
		{"helper_test.pyi", false},
		{"helper_test", false},
		{"_test.py", true},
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
		{"pkg/tests.py", "import pytest\n" + function, true},
		{"test.py", class, true},
		{"test_x.py", "if __name__ == '__main__':\n    check()\n", true},
		{"testx.py", class, true},
		{"test_helpers.py", "def build(): pass\n", false},
		{"testutils.py", function, false},
		{"tests.py", function, false},
		{"x_test.py", class, false},
		{"checks.py", class, false},
		{"test_x.pyi", function, false},
	} {
		if got := misnamedTest(tc.name, ParseModule([]byte(tc.content))); got != tc.want {
			t.Errorf("misnamedTest(%q, %q) = %v, want %v", tc.name, tc.content, got, tc.want)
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
