package python

import (
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"
)

func absoluteRoots(imports []Import) []string {
	set := make(map[string]bool)
	for _, imp := range imports {
		if imp.Level == 0 {
			root, _, _ := strings.Cut(imp.Module, ".")
			set[root] = true
		}
	}
	return slices.Sorted(maps.Keys(set))
}

func TestParseImportsKeepsNamesAndLevels(t *testing.T) {
	got := ParseModule([]byte("import a.b\nfrom . import x\nfrom ..p.q import (y as z, w)\nfrom .m import *\nfrom r.s import t\n")).Imports
	want := []Import{
		{Level: 1, Names: []string{"x"}},
		{Level: 2, Module: "p.q", Names: []string{"w", "y"}},
		{Level: 1, Module: "m"},
		{Module: "a.b"},
		{Module: "r.s", Names: []string{"t"}},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %+v, want %+v", got, want)
	}
}

func TestParseImports(t *testing.T) {
	cases := []struct {
		name   string
		source string
		want   []string
	}{
		{"empty", "", nil},
		{"plain", "import foo\n", []string{"foo"}},
		{"stdlib", "import os\n", []string{"os"}},
		{"dotted", "import foo.bar\n", []string{"foo"}},
		{"list", "import a, b.c as d, e\n", []string{"a", "b", "e"}},
		{"asPrefix", "import assignment\n", []string{"assignment"}},
		{"spacedDot", "import a . b\n", []string{"a"}},
		{"trailingDot", "import a . \n", nil},
		{"starSkipped", "import a, *\n", []string{"a"}},
		{"semicolons", "import a; import b\n", []string{"a", "b"}},
		{"continuation", "import a, \\\n b\n", []string{"a", "b"}},
		{"noTrailingNewline", "import foo", []string{"foo"}},
		{"trailingSpace", "import a as b ", []string{"a"}},
		{"from", "from x import y\n", []string{"x"}},
		{"fromDotted", "from x.y import c, d\n", []string{"x"}},
		{"fromParen", "from x import (a,\n b)\n", []string{"x"}},
		{"fromStar", "from x import *\n", []string{"x"}},
		{"fromNoNewline", "from foo import bar", []string{"foo"}},
		{"fromNoImport", "from foo bar\n", nil},
		{"fromContinuation", "from foo \\\n import bar\n", []string{"foo"}},
		{"namesContinuation", "from foo import \\\n bar\n", []string{"foo"}},
		{"unclosedParen", "from foo import (a,\n b", nil},
		{"semicolonParen", "from foo import (a; b)\n", []string{"foo"}},
		{"typeChecking", "if TYPE_CHECKING:\n    from _typeshed import X\n", nil},
		{"typingTypeChecking", "if typing.TYPE_CHECKING:\n    import a\n", nil},
		{"typeCheckingElse", "if TYPE_CHECKING:\n    import a\nelse:\n    import b\n", []string{"b"}},
		{"typeCheckingDynamic", "if TYPE_CHECKING:\n    import_module(\"p\")\n", nil},
		{"relativeBare", "from . import foo\n", nil},
		{"relativeModule", "from .foo import bar\n", nil},
		{"fromNewline", "from\n", nil},
		{"fromEOF", "from", nil},
		{"fromSemicolon", "from; import os\n", []string{"os"}},
		{"raiseFrom", "try:\n    pass\nexcept E as exc:\n    raise V() from exc\n", nil},
		{"indentedFrom", "if x:\n    from foo import bar\n", []string{"foo"}},
		{"noImports", "x = 1\n", nil},
		{"comment", "# import foo\n", nil},
		{"trailingComment", "import a # import b\n", []string{"a"}},
		{"doubleString", "\"import foo\"\nimport y\n", []string{"y"}},
		{"tripleSingle", "'''import foo'''\nimport y\n", []string{"y"}},
		{"tripleDouble", "\"\"\"import foo\"\"\"\nimport y\n", []string{"y"}},
		{"escapedQuote", "\"a\\\"x\"\nimport y\n", []string{"y"}},
		{"tripleEscape", "\"\"\"a\\nb\"\"\"\nimport z\n", []string{"z"}},
		{"unterminatedLine", "\"abc\nimport y\n", []string{"y"}},
		{"unterminatedEOF", "\"abc", nil},
		{"unterminatedTriple", "\"\"\"abc", nil},
		{"bareIdentifier", "x = import_module\n", nil},
		{"dynamic", "from importlib import import_module\nimport_module(\"plug\")\n", []string{"importlib", "plug"}},
		{"dynamicAttr", "import mod\nmod.import_module('plug.sub')\n", []string{"mod", "plug"}},
		{"dynamicTriple", "import_module(\"\"\"plug\"\"\")\n", []string{"plug"}},
		{"dynamicNewlines", "import_module(\n\"plug\"\n)\n", []string{"plug"}},
		{"dynamicComputed", "import_module(name)\n", nil},
		{"dynamicUnterminated", "import_module(\"abc)\n", nil},
		{"dynamicTripleUnterminated", "import_module(\"\"\"abc)\n", nil},
		{"dynamicEmpty", "import_module(\"\")\n", nil},
		{"dynamicRelative", "import_module(\".hidden\")\n", nil},
		{"dynamicFString", "import_module(f\"{pkg}.x\")\n", nil},
		{"dynamicFStringPlugin", "import_module(f\"plug.{x}\")\n", nil},
		{"dynamicFStringUpper", "import_module(Rf'plug')\n", nil},
		{"dynamicRejected", "import_module(b\"plug\")\nimport_module(\"pl\\x75g\")\n", nil},
		{"dynamicConcat", "import_module(\"plug\" \".sub\")\n", []string{"plug"}},
		{"dynamicCommentFirst", "import_module(  # load\n    \"plug\",\n)\n", []string{"plug"}},
		{"dynamicFStringThenPlain", "import_module(f\"{x}\")\nimport_module(\"plug\")\n", []string{"plug"}},
		{"pluginsList", "pytest_plugins = [\"a.fix\", 'b']\n", []string{"a", "b"}},
		{"pluginsString", "pytest_plugins = \"a.fix\"\n", []string{"a"}},
		{"pluginsCommaString", "pytest_plugins = \"a.fix, b.more,,\"\n", []string{"a", "b"}},
		{"pluginsTuple", "pytest_plugins = (\"a\", \"b\")\n", []string{"a", "b"}},
		{"pluginsBareTuple", "pytest_plugins = \"a\", \"b\"\n", []string{"a", "b"}},
		{"pluginsSingleTuple", "pytest_plugins = (\"a\",)\n", []string{"a"}},
		{"pluginsParen", "pytest_plugins = (\n    # db\n    \"a\"\n)\n", []string{"a"}},
		{"pluginsAnnotated", "pytest_plugins: list[str] = [\"a\"]\n", []string{"a"}},
		{"pluginsAnnotatedOnly", "pytest_plugins: list[str]\n", nil},
		{"pluginsChained", "pytest_plugins = other = [\"a\"]\n", []string{"a"}},
		{"pluginsChainedInner", "other = pytest_plugins = [\"a\"]\n", []string{"a"}},
		{"pluginsConcat", "pytest_plugins = [\"pkg.\" \"fix\", (\"b\"\n \"c\")]\n", []string{"bc", "pkg"}},
		{"pluginsConcatDynamic", "pytest_plugins = [\"a\" f\"{x}\"]\n", nil},
		{"pluginsMixed", "pytest_plugins = [\"a\", name, \"b\" + c, *rest, \"d\"]\n", []string{"a", "d"}},
		{"pluginsRawUnicode", "pytest_plugins = [r\"a\", u'b', R'''c''']\n", []string{"a", "b", "c"}},
		{"pluginsRejected", "pytest_plugins = [b\"a\", f\"b\", \"c\\x64\"]\n", nil},
		{"pluginsMultiline", "pytest_plugins = [\n    \"a\",  # first\n    \"b\",\n]\n", []string{"a", "b"}},
		{"pluginsConditional", "if x:\n    pytest_plugins = [\"a\"]\nelse:\n    pytest_plugins = [\"b\"]\n", []string{"a", "b"}},
		{"pluginsTry", "try:\n    pytest_plugins = [\"a\"]\nexcept E:\n    pass\n", []string{"a"}},
		{"pluginsFunction", "def f():\n    pytest_plugins = [\"a\"]\n", nil},
		{"pluginsDecorated", "@d\ndef f():\n    pytest_plugins = [\"a\"]\n", nil},
		{"pluginsClass", "class C:\n    pytest_plugins = [\"a\"]\n", nil},
		{"pluginsAttribute", "mod.pytest_plugins = [\"a\"]\n", nil},
		{"pluginsOtherName", "plugins = [\"a\"]\n", nil},
		{"pluginsDynamic", "pytest_plugins = make()\n", nil},
		{"pluginsRelative", "pytest_plugins = [\".local\"]\n", nil},
		{"pluginsBuiltin", "pytest_plugins = [\"pytester\", \"capture\", \"a\"]\n", []string{"a"}},
		{"pluginsBuiltinDotted", "pytest_plugins = \"logging.sub\"\n", []string{"logging"}},
		{"pluginsWithImports", "import os\nimport a\npytest_plugins = [\"a.x\", \"b\"]\n", []string{"a", "b", "os"}},
	}
	for _, tc := range cases {
		if got := absoluteRoots(ParseModule([]byte(tc.source)).Imports); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s: ParseImports = %q, want %q", tc.name, got, tc.want)
		}
	}
}

func TestParseModuleMentions(t *testing.T) {
	for source, want := range map[string][]Import{
		"if TYPE_CHECKING:\n    from pkg.demo import extra\nelse:\n    import b\n": {{Module: "pkg.demo", Names: []string{"extra"}}},
		"if typing.TYPE_CHECKING:\n    import_module(\"p.q\")\n":                   {{Module: "p.q"}},
		"import_module(\".extra\", __package__)\n":                                 {{Level: 1, Module: "extra"}},
		"import_module(\"..extra\", package=__package__)\n":                        {{Level: 2, Module: "extra"}},
		"import_module(\"..extra\", \"pkg.demo\")\n":                               {{Module: "pkg.extra"}},
		"import_module(\"plug\")\n":                                                nil,
	} {
		if got := ParseModule([]byte(source)).Mentioned; !reflect.DeepEqual(got, want) {
			t.Errorf("Mentioned of %q = %+v, want %+v", source, got, want)
		}
	}
}

func TestParseImportsOptional(t *testing.T) {
	cases := []struct {
		name   string
		source string
		want   map[string]bool
	}{
		{"importError", "try:\n    import fast\nexcept ImportError:\n    fast = None\n", map[string]bool{"fast": true}},
		{"moduleNotFound", "try:\n    from fast import x\nexcept ModuleNotFoundError as e:\n    pass\n", map[string]bool{"fast": true}},
		{"tuple", "try:\n    import fast\nexcept (OSError, ImportError):\n    pass\n", map[string]bool{"fast": true}},
		{"bare", "try:\n    import fast\nexcept:\n    pass\n", map[string]bool{"fast": true}},
		{"secondClause", "try:\n    import fast\nexcept ValueError:\n    pass\nexcept ImportError:\n    pass\n", map[string]bool{"fast": true}},
		{"otherError", "try:\n    import fast\nexcept ValueError:\n    pass\n", map[string]bool{"fast": false}},
		{"finallyOnly", "try:\n    import fast\nfinally:\n    pass\n", map[string]bool{"fast": false}},
		{"fallbackRequired", "try:\n    import fast\nexcept ImportError:\n    import slow\nelse:\n    import extra\n", map[string]bool{"fast": true, "slow": false, "extra": false}},
		{"nested", "try:\n    try:\n        import fast\n    except ValueError:\n        pass\nexcept ImportError:\n    pass\n", map[string]bool{"fast": true}},
		{"suppress", "with contextlib.suppress(ImportError):\n    import fast\nimport slow\n", map[string]bool{"fast": true, "slow": false}},
		{"suppressAmongItems", "with open(p) as f, suppress(OSError, ModuleNotFoundError):\n    import fast\n", map[string]bool{"fast": true}},
		{"suppressOther", "with suppress(OSError):\n    import fast\n", map[string]bool{"fast": false}},
		{"withoutSuppress", "with guard(ImportError):\n    import fast\n", map[string]bool{"fast": false}},
		{"requiredWins", "import fast\ntry:\n    import fast\nexcept ImportError:\n    pass\n", map[string]bool{"fast": false}},
		{"requiredWinsAfter", "try:\n    import fast\nexcept ImportError:\n    pass\nimport fast\n", map[string]bool{"fast": false}},
	}
	for _, tc := range cases {
		got := make(map[string]bool)
		for _, imp := range ParseModule([]byte(tc.source)).Imports {
			got[imp.Module] = imp.Optional
		}
		if !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s: optional = %v, want %v", tc.name, got, tc.want)
		}
	}
}

func TestIsStdLib(t *testing.T) {
	if !IsStdLib("os") || !IsStdLib("sys") || !IsStdLib("importlib") || !IsStdLib("sitecustomize") {
		t.Error("stdlib identities not recognized")
	}
	if IsStdLib("helper") || IsStdLib("") || IsStdLib("os.path") {
		t.Error("non-stdlib identities recognized as stdlib")
	}
}

func TestNewerStdlibModulesAreAbsentFromThePinnedStdlib(t *testing.T) {
	for name := range newerStdlibModules {
		if _, pinned := stdlibModules[name]; pinned {
			t.Errorf("%s is in the pinned standard library, so remove it from stdlib_newer_modules.txt", name)
		}
	}
}

func TestTestCases(t *testing.T) {
	for _, tc := range []struct {
		name, content string
		want          bool
	}{
		{"unittest class", "import unittest\nclass A(unittest.TestCase):\n    def test_a(self): pass\n", true},
		{"decorated class", "from django.test import TestCase, tag\n@tag('slow')\nclass A(TestCase):\n    def test_a(self): pass\n", true},
		{"async method", "from django.test import TestCase\nclass A(TestCase):\n    async def test_a(self): pass\n", true},
		{"pytest function", "import pytest\ndef test_a(db): pass\n", true},
		{"base class without tests", "import unittest\nclass A(unittest.TestCase):\n    def setUp(self): pass\n", false},
		{"class without a base", "class A:\n    def test_a(self): pass\n", false},
		{"predicate", "def test_odd(value): return value % 2\n", false},
		{"template of startapp", "from django.test import TestCase\n\n# Create your tests here.\n", false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got := ParseModule([]byte(tc.content)).TestCases; got != tc.want {
				t.Errorf("TestCases = %v, want %v", got, tc.want)
			}
		})
	}
}
