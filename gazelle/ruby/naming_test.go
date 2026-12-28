package ruby

import "testing"

func TestIsTestSource(t *testing.T) {
	cases := []struct {
		pkg, src string
		want     bool
	}{
		{"", "demo_spec.rb", true},
		{"pkg", "demo_test.rb", true},
		{"test", "test_server.rb", true},
		{"test", "spec_server.rb", true},
		{"", "spec/unit/spec_server.rb", true},
		{"test/lib", "test_server.rb", true},
		{"", "test_server.rb", false},
		{"lib/acme/test", "test_server.rb", false},
		{"test", "test_helper.rb", false},
		{"spec", "spec_helper.rb", false},
		{"test", "demo.rb", false},
		{"", "contest.rb", false},
		{"", "demo_spec.rb.bak", false},
	}
	for _, c := range cases {
		if got := IsTestSource(c.pkg, c.src); got != c.want {
			t.Errorf("IsTestSource(%q, %q) = %v, want %v", c.pkg, c.src, got, c.want)
		}
	}
}

func TestDirTargetName(t *testing.T) {
	got, err := DirTargetName("pkg/demo-pkg")
	if err != nil || got != "demo_pkg" {
		t.Errorf("DirTargetName = %q, %v; want demo_pkg", got, err)
	}
}

func TestClassIdentity(t *testing.T) {
	if got := ClassIdentity("pkg/demo.rb"); got != "demo" {
		t.Errorf("ClassIdentity = %q, want demo", got)
	}
}

func TestLoadPath(t *testing.T) {
	cases := []struct{ pkg, src, want string }{
		{"lib/acme", "widget.rb", "acme/widget"},
		{"gems/x/lib/acme", "widget.rb", "acme/widget"},
		{"lib", "widget.rb", "widget"},
		{"app", "main.rb", "main"},
		{"", "a.rb", "a"},
		{"lib/x/lib", "y.rb", "y"},
		{"lib", "acme/widget.rb", "acme/widget"},
		{"app", "sub/main.rb", "sub/main"},
		{"", "lib/a/b.rb", "a/b"},
	}
	for _, c := range cases {
		if got := LoadPath(c.pkg, c.src); got != c.want {
			t.Errorf("LoadPath(%q, %q) = %q, want %q", c.pkg, c.src, got, c.want)
		}
	}
}
