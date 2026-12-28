package python

import "testing"

func TestProgramOf(t *testing.T) {
	const guarded = "if __name__ == \"__main__\":\n    print(1)\n"
	for _, tc := range []struct {
		name, src, content string
		inPackage          bool
		runs, asModule     bool
	}{
		{"main guard", "tool.py", guarded, true, true, false},
		{"top-level call of main", "tool.py", "import sys\nsys.exit(main())\n", true, true, false},
		{"library", "tool.py", "def main():\n    return 0\n", true, false, false},
		{"script without main", "tool.py", "print(1)\n", true, false, false},
		{"main.py script", "main.py", "print(1)\n", false, true, false},
		{"main.py library", "main.py", "def greet():\n    return 0\n", true, false, false},
		{"__main__.py", "__main__.py", "print(1)\n", true, true, false},
		{"__main__.py in a package", "__main__.py", "from .cli import main\nmain()\n", true, true, true},
		{"main.py in a package", "main.py", "from .cli import run\nrun()\n", true, true, true},
		{"relative import outside a package", "__main__.py", "from .cli import main\nmain()\n", false, false, false},
		{"relative import in another file", "tool.py", "from .cli import run\n" + guarded, true, false, false},
		{"optional relative import", "tool.py", "try:\n    from . import a\nexcept ImportError:\n    import a\n" + guarded, true, true, false},
		{"test", "tests/test_tool.py", guarded, false, false, false},
		{"conftest", "conftest.py", guarded, false, false, false},
		{"package", "__init__.py", guarded, true, false, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got := programOf(tc.src, ParseModule([]byte(tc.content)), tc.inPackage)
			if got.runs != tc.runs || got.asModule != tc.asModule {
				t.Errorf("programOf(%q) = runs %v as module %v, want %v and %v", tc.src, got.runs, got.asModule, tc.runs, tc.asModule)
			}
		})
	}
}
