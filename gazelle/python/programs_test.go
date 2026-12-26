package python

import "testing"

func TestIsProgram(t *testing.T) {
	const guarded = "if __name__ == \"__main__\":\n    print(1)\n"
	for _, tc := range []struct {
		name, src, content string
		want               bool
	}{
		{"main guard", "tool.py", guarded, true},
		{"top-level call of main", "tool.py", "import sys\nsys.exit(main())\n", true},
		{"library", "tool.py", "def main():\n    return 0\n", false},
		{"script without main", "tool.py", "print(1)\n", false},
		{"main.py", "main.py", "print(1)\n", true},
		{"__main__.py", "__main__.py", "print(1)\n", true},
		{"relative import", "__main__.py", "from .cli import main\nmain()\n", false},
		{"optional relative import", "tool.py", "try:\n    from . import a\nexcept ImportError:\n    import a\n" + guarded, true},
		{"test", "tool_test.py", guarded, false},
		{"conftest", "conftest.py", guarded, false},
		{"package", "__init__.py", guarded, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := isProgram(tc.src, ParseModule([]byte(tc.content))); got != tc.want {
				t.Errorf("isProgram(%q) = %v, want %v", tc.src, got, tc.want)
			}
		})
	}
}
