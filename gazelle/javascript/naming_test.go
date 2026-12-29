package javascript

import "testing"

func TestIsTestFile(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"core.test.svelte.js", true},
		{"core.spec.svelte.js", true},
		{"core.svelte.test.js", true},
		{"core.svelte.js", false},
		{"core.test.page.js", false},
		{"helper.test.js", true},
		{"pkg/helper_test.jsx", true},
		{"helper.test.mjs", true},
		{"helper_test.cjs", true},
		{"helper.js", false},
		{"test_helper.js", false},
		{"hello.test.js", true},
		{"x.spec.jsx", true},
		{"x.test.cjs", true},
		{"x.test.ts", false},
		{"tests/helper.js", false},
		{"helper_test.d.ts", false},
		{"helper_test", false},
		{"_test.js", true},
		{"helper.test.ts", false},
	}
	for _, tc := range cases {
		if got := IsTestFile(tc.name); got != tc.want {
			t.Errorf("IsTestFile(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestModuleName(t *testing.T) {
	cases := []struct {
		name string
		want string
	}{
		{"demo.js", "demo"},
		{"pkg/my-mod.jsx", "my-mod"},
		{"entry.mjs", "entry"},
		{"plain", "plain"},
		{"archive.tar.js", "archive.tar"},
	}
	for _, tc := range cases {
		if got := ModuleName(tc.name); got != tc.want {
			t.Errorf("ModuleName(%q) = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestIsEntryFile(t *testing.T) {
	cases := []struct {
		name string
		want bool
	}{
		{"main.js", true},
		{"pkg/main.jsx", true},
		{"main.mjs", true},
		{"main.cjs", true},
		{"main_test.js", false},
		{"helper.js", false},
		{"main.ts", false},
		{"main", false},
		{"index.js", false},
		{"app.jsx", false},
		{"cli.mjs", false},
		{"pkg/index.cjs", false},
		{"bin.js", false},
		{"src/app.js", false},
	}
	for _, tc := range cases {
		if got := IsEntryFile(tc.name); got != tc.want {
			t.Errorf("IsEntryFile(%q) = %v, want %v", tc.name, got, tc.want)
		}
	}
}
