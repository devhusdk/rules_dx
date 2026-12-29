package dispatch

import (
	"cmp"
	"context"
	"flag"
	"maps"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/config"
	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/bazelbuild/bazel-gazelle/merger"
	"github.com/bazelbuild/bazel-gazelle/rule"
	"github.com/bazelbuild/bazel-gazelle/walk"
	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func unresolved(target, file, hint string) string {
	return "typescript: //pkg/demo:" + target + ": unresolved import \"pkg/demo/" + file + "\"; " + hint +
		"add a local one-source library or declaration file, or an exact # gazelle:resolve mapping, or a tsconfig/jsconfig paths alias (relative imports use the workspace path, with the module extension removed, or <path>/index, and also search JavaScript targets); " +
		"or add \"# gazelle:dx_ignore_import typescript pkg/demo/" + file + "\" to pkg/demo/BUILD.bazel"
}

func compiledBy(target, file, kind, name string) string {
	return unresolved(target, file, "the file is in the srcs of "+kind+" //pkg/demo:"+name+", which nothing can import; move the imported code to a typescript_library; ")
}

func TestRunsAgainAfterFilesChange(t *testing.T) {
	type files = map[string]string
	const (
		checks      = "#[cfg(test)]\nmod checks;\n"
		reads       = "const A: &str = include_str!(\"../a.txt\");\n"
		check       = "#[test]\nfn t() {}\n"
		fromPackage = "const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/a.txt\"));\n"
		packageDir  = `{"CARGO_MANIFEST_DIR":"$${pwd}/pkg/demo"}`
		selected    = "select({\"//os:windows\":[\"//x:win.txt\"],\"//conditions:default\":[]})"
		shTest      = "sh_test(\n    name = \"smoke\",\n    srcs = [\"smoke.sh\"],\n)\n"
		library     = "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    compile_data = [\"a.txt\"] + select({\n        \"//os:windows\": [\"//x:win.txt\"],\n        \"//conditions:default\": [],\n    }),\n    crate_name = \"demo\",\n    crate_root = \"src/lib.rs\",\n)\n"
	)
	variants := "rust_library(\n    name = \"demo_slow\",\n    srcs = [\"src/lib.rs\"],\n    compile_data = [\"a.txt\"],\n    crate_features = [\"slow\"],\n    crate_root = \"src/lib.rs\",\n)\n\n" +
		"rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n\n" +
		"rust_test(\n    name = \"demo_test\",\n    crate = \":demo\",\n)\n\n" +
		"rust_test(\n    name = \"demo_slow_test\",\n    compile_data = [\"a.txt\"],\n    crate = \":demo\",\n    crate_features = [\"slow\"],\n)\n\n" +
		"rust_test(\n    name = \"api_test\",\n    srcs = [\"tests/api.rs\"],\n    crate_root = \"tests/api.rs\",\n)\n\n" +
		"rust_test(\n    name = \"api_slow_test\",\n    srcs = [\"tests/api.rs\"],\n    compile_data = [\"a.txt\"],\n    crate_features = [\"slow\"],\n    crate_root = \"tests/api.rs\",\n)\n"
	const typosConfig = "dx_tool_config(\n    name = \"words\",\n    src = \"words.toml\",\n    tool = \"typos\",\n)\n"
	configs := files{"words.toml": "[default.extend-words]\ndx = \"dx\"\n", "other.toml": "a = 1\n"}
	ownLibrary := files{"words_file": "toml_library", "words_file.srcs": `["words.toml"]`, "words_file.aspect_hints": `[":words"]`, "toml_files.srcs": `["other.toml"]`}
	sharedLibrary := files{"words_file": "", "toml_files.srcs": `["other.toml","words.toml"]`}
	for _, tc := range []struct {
		name, lang, build, rel string
		steps                  []fixture.Step
	}{
		{
			name: "test data follows a crate with a select", lang: "rust", build: library,
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": reads + checks, "src/checks.rs": "const T: &str = include_str!(\"../t.txt\");\n" + check, "a.txt": "", "t.txt": ""},
					Want:  files{"demo.compile_data": `["a.txt"]+` + selected, "demo_test.compile_data": `["a.txt","t.txt"]+` + selected},
				},
				{
					Write:  files{"src/checks.rs": "const T: &str = include_str!(\"../u.txt\");\n" + check, "u.txt": ""},
					Remove: []string{"t.txt"},
					Want:   files{"demo.compile_data": `["a.txt"]+` + selected, "demo_test.compile_data": `["a.txt","u.txt"]+` + selected},
				},
				{
					Write:  files{"src/lib.rs": checks},
					Remove: []string{"a.txt"},
					Want:   files{"demo.compile_data": selected, "demo_test.compile_data": `["u.txt"]+` + selected},
				},
			},
		},
		{
			name: "test data follows a crate with a plain list", lang: "rust",
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": reads + checks, "src/checks.rs": "const T: &str = include_str!(\"../t.txt\");\n" + check, "a.txt": "", "t.txt": ""},
					Want:  files{"demo.compile_data": `["a.txt"]`, "demo_test.compile_data": `["a.txt","t.txt"]`},
				},
				{
					Write:  files{"src/lib.rs": checks},
					Remove: []string{"a.txt"},
					Want:   files{"demo.compile_data": "", "demo_test.compile_data": `["t.txt"]`},
				},
				{
					Write: files{"src/lib.rs": "const B: &str = include_str!(\"../b.txt\");\n" + checks, "b.txt": ""},
					Want:  files{"demo.compile_data": `["b.txt"]`, "demo_test.compile_data": `["b.txt","t.txt"]`},
				},
				{
					Replace: `compile_data = ["b.txt"]`, New: `compile_data = ["//x:y.txt", "b.txt"]`,
					Want: files{"demo.compile_data": `["//x:y.txt","b.txt"]`, "demo_test.compile_data": `["//x:y.txt","b.txt","t.txt"]`},
				},
				{
					Write:  files{"src/lib.rs": "const B: &str = include_str!(\"../b.txt\");\n"},
					Remove: []string{"src/checks.rs"},
					Want:   files{"demo.compile_data": `["//x:y.txt","b.txt"]`, "demo_test": ""},
				},
			},
		},
		{
			name: "a test finds the folder of its package while it includes a file from there", lang: "rust",
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": fromPackage + "#[cfg(test)]\n" + "mod checks;\n", "src/checks.rs": check, "tests/api.rs": fromPackage + check, "tests/run.rs": check, "a.txt": ""},
					Want: files{
						"demo.compile_data": `["a.txt"]`, "demo.rustc_env": "",
						"demo_test.compile_data": `["a.txt"]`, "demo_test.rustc_env": packageDir,
						"api_test.compile_data": `["a.txt"]`, "api_test.rustc_env": packageDir,
						"run_test.rustc_env": "",
					},
				},
				{
					Replace: `name = "api_test",`, New: "name = \"api_test\",\n    env = {},",
					Write: files{"tests/api.rs": fromPackage + "const DIR: &str = env!(\"CARGO_MANIFEST_DIR\");\n" + check},
					Want:  files{"api_test.compile_data": `["a.txt"]`, "api_test.rustc_env": ""},
					Skipped: []string{
						`pkg/demo/BUILD.bazel cannot build rust_test "api_test": an include macro needs env!("CARGO_MANIFEST_DIR") to be the absolute directory, and rustc refuses to keep that directory for the other use of env!("CARGO_MANIFEST_DIR") in the crate; give the include macro a path relative to its source file`,
					},
				},
				{Remove: []string{"tests/api.rs", "tests/run.rs", "src/lib.rs", "src/checks.rs"}, Want: files{"demo": "", "demo_test": "", "run_test": ""}},
			},
		},
		{
			name: "a wrapping test stays without the last test", lang: "rust",
			build: "rust_test(\n    name = \"by_hand\",\n    compile_data = [\"t.txt\"],\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": "#[cfg(test)]\nmod tests {\n    const T: &str = include_str!(\"../t.txt\");\n    #[test]\n    fn t() {}\n}\n", "t.txt": ""},
					Want:  files{"by_hand.compile_data": `["t.txt"]`},
				},
				{
					Replace: "rust_library(", New: "rust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    compile_data = [\"t.txt\"],\n    crate = \":demo\",\n)\n\nrust_library(",
					Write: files{"src/lib.rs": "pub fn f() {}\n"},
					Want:  files{"by_hand": "rust_test", "demo": "rust_library", "demo_test.compile_data": `["t.txt"]`},
				},
				{Remove: []string{"src/lib.rs"}, Want: files{"by_hand": "", "demo": "", "demo_test": ""}},
			},
		},
		{
			name: "variants of a crate and its tests stay", lang: "rust", build: variants,
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": reads + "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n", "tests/api.rs": "const A: &str = include_str!(\"../a.txt\");\n" + check, "a.txt": ""},
					Want: files{
						"demo_slow.compile_data":      `["a.txt"]`,
						"demo_slow_test.compile_data": `["a.txt"]`,
						"api_slow_test.compile_data":  `["a.txt"]`,
						"demo_test":                   "rust_test",
						"api_test.compile_data":       `["a.txt"]`,
					},
				},
				{Remove: []string{"tests/api.rs"}, Want: files{"demo_slow": "rust_library", "demo_slow_test": "rust_test", "api_slow_test": "rust_test", "api_test": ""}},
			},
		},
		{
			name: "a test whose cases come from a macro stays", lang: "rust",
			build: "rust_test(\n    name = \"demo_test\",\n    compile_data = [\"a.txt\"],\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": "macro_rules! cases {\n    ($name:ident) => {\n        #[test]\n        fn $name() {}\n    };\n}\ncases!(works);\n", "a.txt": ""},
					Want:  files{"demo_test.compile_data": `["a.txt"]`},
				},
				{Write: files{"src/lib.rs": "proptest! {\n    #[test]\n    fn works(x in 0..3) {}\n}\n"}, Want: files{"demo_test.compile_data": `["a.txt"]`}},
			},
		},
		{
			name: "a binary does not take the test of the library it shares a name with", lang: "rust",
			build: "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n)\n\nrust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", "src/lib.rs": "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}\n", "src/main.rs": "macro_rules! make_main {\n    () => {\n        fn main() {}\n    };\n}\nmake_main!();\n"},
				Want:  files{"demo": "rust_library", "demo_test.crate": `":demo"`, "demo_bin": "rust_binary", "demo_bin_test": ""},
			}},
		},
		{
			name: "a binary does not take the test of a macro-only library with computed sources", lang: "rust",
			build: "SRCS = [\"src/lib.rs\"]\n\nrust_library(\n    name = \"demo\",\n    srcs = SRCS,\n)\n\nrust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", "src/lib.rs": "macro_rules! cases {\n    ($name:ident) => {\n        #[test]\n        fn $name() {}\n    };\n}\ncases!(works);\n", "src/main.rs": "macro_rules! make_main {\n    () => {\n        fn main() {}\n    };\n}\nmake_main!();\n"},
				Want:  files{"demo": "rust_library", "demo_test.crate": `":demo"`, "demo_bin": "rust_binary", "demo_bin_test": ""},
			}},
		},
		{
			name: "a binary with computed sources keeps its macro-only test", lang: "rust",
			build: "SRCS = [\"src/main.rs\"]\n\nrust_binary(\n    name = \"demo\",\n    srcs = SRCS,\n)\n\nrust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", "src/main.rs": "macro_rules! make_main {\n    () => {\n        fn main() {}\n    };\n}\nmake_main!();\n"},
				Want:  files{"demo": "rust_binary", "demo_test.crate": `":demo"`},
			}},
		},
		{
			name: "a macro-only test stays when its crate's root moves", lang: "rust",
			build: "rust_library(\n    name = \"demo\",\n    srcs = [\"lib.rs\"],\n    crate_root = \"lib.rs\",\n)\n\nrust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\npath = \"lib.rs\"\n", "lib.rs": "macro_rules! cases {\n    ($name:ident) => {\n        #[test]\n        fn $name() {}\n    };\n}\ncases!(works);\n"}, Want: files{"demo": "rust_library", "demo_test.crate": `":demo"`}},
				{Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n", "src/lib.rs": "macro_rules! cases {\n    ($name:ident) => {\n        #[test]\n        fn $name() {}\n    };\n}\ncases!(works);\n"}, Remove: []string{"lib.rs"}, Want: files{"demo.srcs": `["src/lib.rs"]`, "demo_test.crate": `":demo"`}},
			},
		},
		{
			name: "a build script and a test without a harness go with their files", lang: "rust",
			steps: []fixture.Step{
				{
					Write: files{
						"Cargo.toml":     "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\n\n[[test]]\nname = \"plain\"\npath = \"tests/plain.rs\"\nharness = false\n",
						"src/lib.rs":     "pub fn f() {}\n",
						"build.rs":       "fn main() {}\n",
						"tests/plain.rs": "fn main() {}\n",
					},
					Want: files{"demo_build_script": "rust_build_script", "plain.use_libtest_harness": "False"},
				},
				{Write: files{"Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"}, Remove: []string{"build.rs", "tests/plain.rs"}, Want: files{"demo": "rust_library", "demo_build_script": "", "plain": ""}},
			},
		},
		{
			name: "a binary goes with main.rs", lang: "rust",
			steps: []fixture.Step{
				{
					Write: files{"src/lib.rs": "pub fn f() {}\n", "src/main.rs": reads + "fn main() {}\n", "a.txt": ""},
					Want:  files{"demo": "rust_library", "demo_bin.compile_data": `["a.txt"]`},
				},
				{Remove: []string{"src/main.rs"}, Want: files{"demo": "rust_library", "demo_bin": ""}},
			},
		},
		{
			name: "the app goes with its sources, not with its .app.src", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
					Want:  files{"demo": "erlang_app", "demo_test": "erlang_test", "demo_test.app": `":demo"`},
				},
				{Remove: []string{"src/demo.app.src"}, Want: files{"demo": "erlang_app", "demo_test": "erlang_test"}},
				{Remove: []string{"src/demo.erl"}, Want: files{"demo": "", "demo_test": ""}},
			},
		},
		{
			name: "a test that writes the default size goes with its app", lang: "erlang",
			build: "erlang_app(\n    name = \"demo\",\n    srcs = [\"src/demo.erl\"],\n)\n\nerlang_test(\n    name = \"demo_test\",\n    size = \"small\",\n    srcs = [\"test/demo_tests.erl\"],\n    app = \":demo\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
					Want:  files{"demo": "erlang_app", "demo_test.size": `"small"`},
				},
				{Remove: []string{"src/demo.app.src", "src/demo.erl"}, Want: files{"demo": "", "demo_test": ""}},
			},
		},
		{
			name: "a unit test goes with its last test function", lang: "rust",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": "pub fn f() {}\n" + check}, Want: files{"demo_test": "rust_test", "demo_test.size": ""}},
				{Write: files{"src/lib.rs": "pub fn f() {}\n"}, Want: files{"demo": "rust_library", "demo_test": ""}},
			},
		},
		{
			name: "a unit test that writes the default size goes with its last test function", lang: "rust",
			build: "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n)\n\nrust_test(\n    name = \"demo_test\",\n    size = \"small\",\n    crate = \":demo\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": "pub fn f() {}\n" + check}, Want: files{"demo_test.size": `"small"`}},
				{Write: files{"src/lib.rs": "pub fn f() {}\n"}, Want: files{"demo": "rust_library", "demo_test": ""}},
			},
		},
		{
			name: "the test goes with its last source", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/a_tests.erl": "-module(a_tests).\n", "test/b_tests.erl": "-module(b_tests).\n"},
					Want:  files{"demo_test.srcs": `["test/a_tests.erl","test/b_tests.erl"]`},
				},
				{Remove: []string{"test/a_tests.erl"}, Want: files{"demo_test.srcs": `["test/b_tests.erl"]`}},
				{Remove: []string{"test/b_tests.erl"}, Want: files{"demo": "erlang_app", "demo_test": ""}},
			},
		},
		{
			name: "the test lists the headers it includes and goes without them", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/a_tests.erl": "-module(a_tests).\n-include(\"support/a.hrl\").\n", "test/support/a.hrl": "", "test/support/b.hrl": ""},
					Want:  files{"demo_test.srcs": `["test/a_tests.erl","test/support/a.hrl"]`},
				},
				{Write: files{"test/support/a.hrl": "-include(\"b.hrl\").\n"}, Want: files{"demo_test.srcs": `["test/a_tests.erl","test/support/a.hrl","test/support/b.hrl"]`}},
				{Write: files{"test/support/a.hrl": ""}, Want: files{"demo_test.srcs": `["test/a_tests.erl","test/support/a.hrl"]`}},
				{Write: files{"test/a_tests.erl": "-module(a_tests).\n"}, Want: files{"demo_test.srcs": `["test/a_tests.erl"]`}},
				{Remove: []string{"test/a_tests.erl"}, Want: files{"demo": "erlang_app", "demo_test": ""}},
			},
		},
		{
			name: "a test of another name outlives its sources beside a header", lang: "erlang",
			build: "erlang_test(\n    name = \"eunit\",\n    srcs = [\"test/gone_tests.erl\", \"test/a.hrl\"],\n    app = \":demo\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/a.hrl": ""},
				Want:  files{"eunit": "erlang_test"},
			}},
		},
		{
			name: "a test with deps goes with its app", lang: "erlang",
			build: "erlang_test(\n    name = \"demo_test\",\n    size = \"small\",\n    srcs = [\"test/demo_tests.erl\"],\n    app = \":demo\",\n    deps = [\"@hex//meck\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
					Want:  files{"demo_test.deps": `["@hex//meck"]`},
				},
				{Remove: []string{"src/demo.erl"}, Want: files{"demo": "", "demo_test": ""}},
			},
		},
		{
			name: "a test that someone changed outlives its last source", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
					Want:  files{"demo_test": "erlang_test"},
				},
				{
					Replace: `app = ":demo",`, New: `size = "large", app = ":demo",`,
					Remove: []string{"test/demo_tests.erl"},
					Want:   files{"demo_test.size": `"large"`},
				},
			},
		},
		{
			name: "a test of another name keeps its sources", lang: "erlang",
			build: "erlang_test(\n    name = \"eunit\",\n    srcs = [\"test/a_tests.erl\"],\n    app = \":demo\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/a_tests.erl": "-module(a_tests).\n"},
					Want:  files{"eunit.srcs": `["test/a_tests.erl"]`, "demo_test": ""},
				},
				{Write: files{"test/b_tests.erl": "-module(b_tests).\n"}, Want: files{"eunit.srcs": `["test/a_tests.erl"]`, "demo_test.srcs": `["test/b_tests.erl"]`}},
			},
		},
		{
			name: "the test keeps a helper that someone added", lang: "erlang",
			build: "erlang_test(\n    name = \"demo_test\",\n    srcs = [\n        \"test/helper.erl\",\n        \"test/old_tests.erl\",\n    ],\n    app = \":demo\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/helper.erl": "-module(helper).\n", "test/other.erl": "-module(other).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
				Want:  files{"demo_test.srcs": `["test/demo_tests.erl","test/helper.erl"]`},
			}},
		},
		{
			name: "only the app without sources goes", lang: "erlang",
			build: "erlang_app(\n    name = \"a\",\n    srcs = [\"src/a.erl\"],\n)\n\nerlang_app(\n    name = \"b\",\n    srcs = [\"src/b.erl\"],\n)\n\n" +
				"erlang_test(\n    name = \"b_test\",\n    size = \"small\",\n    srcs = [\"test/b_tests.erl\"],\n    app = \":b\",\n)\n",
			steps: []fixture.Step{{
				Write: files{"src/b.erl": "-module(b).\n", "test/b_tests.erl": "-module(b_tests).\n"},
				Want:  files{"a": "", "b": "erlang_app", "b_test.app": `":b"`},
			}},
		},
		{
			name: "a second app beside the one of .app.src stays", lang: "erlang",
			build: "erlang_app(\n    name = \"b\",\n    srcs = [\"src/b.erl\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "src/b.erl": "-module(b).\n"},
				Want:  files{"demo": "erlang_app", "b.srcs": `["src/b.erl"]`},
			}},
		},
		{
			name: "a renamed application keeps its target", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n"},
					Want:  files{"demo": "erlang_app", "demo.app_name": ""},
				},
				{Write: files{"src/demo.app.src": "{application, shop, []}.\n"}, Want: files{"demo.app_name": `"shop"`, "shop": ""}},
			},
		},
		{
			name: "a NIF named after the application leaves the name to it", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n-on_load(init/0).\ninit() -> erlang:load_nif(\"priv/demo\", 0).\n", "c_src/demo.c": ""},
					Want:  files{"demo": "erlang_nif", "demo_app.app_name": `"demo"`, "demo_app.nifs": `[":demo"]`},
				},
				{Remove: []string{"src/demo.erl", "c_src/demo.c"}, Want: files{"demo": "", "demo_app": ""}},
			},
		},
		{
			name: "a renamed NIF replaces the generated one only", lang: "erlang",
			build: "erlang_nif(\n    name = \"mine\",\n    srcs = [\"c_src/demo.c\"],\n    copts = [\"-O3\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n-on_load(init/0).\ninit() -> erlang:load_nif(\"./old\", 0).\n", "c_src/demo.c": ""},
					Want:  files{"old": "erlang_nif", "mine": "erlang_nif", "demo.nifs": `[":old"]`},
				},
				{
					Write: files{"src/demo.erl": "-module(demo).\n-on_load(init/0).\ninit() -> erlang:load_nif(\"./new\", 0).\n"},
					Want:  files{"old": "", "new": "erlang_nif", "mine.copts": `["-O3"]`, "demo.nifs": `[":new"]`},
				},
			},
		},
		{
			name: "a source that a macro may write counts as there", lang: "elixir",
			build: "generate(name = \"gen\")\n\nelixir_app(\n    name = \"demo\",\n    srcs = [\"lib/demo.ex\"],\n)\n",
			steps: []fixture.Step{{Want: files{"demo.srcs": `["lib/demo.ex"]`}, Broken: []string{`elixir_app "demo" in pkg/demo/BUILD.bazel stays: pkg/demo/lib/demo.ex does not exist, and dx cannot tell whether a macro writes it; delete the target if none does, or add "# keep" above it`}}},
		},
		{
			name: "a source that a macro may write counts as there", lang: "julia",
			build: "generate(name = \"gen\")\n\njulia_library(\n    name = \"Demo\",\n    srcs = [\"src/Demo.jl\"],\n)\n",
			steps: []fixture.Step{{Want: files{"Demo.srcs": `["src/Demo.jl"]`}, Broken: []string{`julia_library "Demo" in pkg/demo/BUILD.bazel stays: pkg/demo/src/Demo.jl does not exist, and dx cannot tell whether a macro writes it; delete the target if none does, or add "# keep" above it`}}},
		},
		{
			name: "rules of another language write no sources", lang: "julia",
			build: "python_library(\n    name = \"tool\",\n    srcs = [\"tool.py\"],\n)\n\njulia_library(\n    name = \"Demo\",\n    srcs = [\"src/Demo.jl\"],\n)\n",
			steps: []fixture.Step{{Want: files{"Demo": "", "tool": "python_library"}}},
		},
		{
			name: "rules outlive mix.exs only with their sources", lang: "elixir",
			steps: []fixture.Step{
				{
					Write: files{"mix.exs": "defmodule Demo.MixProject do\n  def project, do: [app: :demo]\nend\n", "lib/demo.ex": "defmodule Demo do\nend\n", "test/demo_test.exs": "defmodule DemoTest do\nend\n"},
					Want:  files{"demo": "elixir_app", "demo_test": "elixir_test"},
				},
				{Remove: []string{"mix.exs"}, Want: files{"demo": "elixir_app", "demo_test": "elixir_test"}},
				{Remove: []string{"lib/demo.ex"}, Want: files{"demo": "", "demo_test": "elixir_test"}},
				{Remove: []string{"test/demo_test.exs"}, Want: files{"demo_test": ""}},
			},
		},
		{
			name: "rules outlive Project.toml only with their sources", lang: "julia",
			steps: []fixture.Step{
				{
					Write: files{"Project.toml": "name = \"Demo\"\nuuid = \"aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa\"\n", "src/Demo.jl": "module Demo\nend\n", "test/runtests.jl": "using Demo\n"},
					Want:  files{"Demo": "julia_library", "Demo_test": "julia_test"},
				},
				{Remove: []string{"Project.toml"}, Want: files{"Demo": "julia_library", "Demo_test": "julia_test"}},
				{Remove: []string{"src/Demo.jl", "test/runtests.jl"}, Want: files{"Demo": "", "Demo_test": ""}},
			},
		},
		{
			name: "the package metadata goes with the last library", lang: "dart",
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": "name: demo\n", "lib/demo.dart": "int a() => 1;\n"}, Want: files{"demo": "dart_library", "pubspec-metadata": "dart_package_metadata"}},
				{Remove: []string{"pubspec.yaml"}, Want: files{"demo": "dart_library", "pubspec-metadata": "dart_package_metadata"}, Broken: []string{`dart_package_metadata "pubspec-metadata" in pkg/demo/BUILD.bazel stays: pkg/demo/pubspec.yaml does not exist; delete the target if nothing needs it`}},
				{Remove: []string{"lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": ""}},
			},
		},
		{
			name: "the package metadata goes with the last library beside pubspec.yaml", lang: "dart",
			build: "dart_package_metadata(\n    name = \"mine\",\n    package_name = \"mine\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": "name: demo\n", "lib/demo.dart": "int a() => 1;\n"}, Want: files{"demo": "dart_library", "pubspec-metadata": "dart_package_metadata"}},
				{Remove: []string{"lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": "", "mine": "dart_package_metadata"}},
			},
		},
		{
			name: "package metadata under a comment stays", lang: "dart",
			build: "# Used by release.sh\ndart_package_metadata(\n    name = \"pubspec-metadata\",\n    package_name = \"demo\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": "name: demo\n", "lib/demo.dart": "int a() => 1;\n"}, Want: files{"demo": "dart_library"}},
				{Remove: []string{"pubspec.yaml", "lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": "dart_package_metadata"}},
			},
		},
		{
			name: "the package metadata stays for a macro call that names it", lang: "dart",
			build: "publish(\n    name = \"p\",\n    metadata = \":pubspec-metadata\",\n    srcs = [\"p.txt\"],\n    out = \"p.zip\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"pubspec.yaml": "name: demo\n", "lib/demo.dart": "int a() => 1;\n"}, Want: files{"demo": "dart_library"}},
				{Remove: []string{"pubspec.yaml", "lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": "dart_package_metadata"}},
			},
		},
		{
			name: "the package metadata stays for another package that names it", lang: "dart",
			steps: []fixture.Step{
				{
					Write: files{"pubspec.yaml": "name: demo\n", "lib/demo.dart": "int a() => 1;\n", "../../x/BUILD.bazel": "dart_library(\n    name = \"x\",\n    package = \"//pkg/demo:pubspec-metadata\",\n)\n"},
					Want:  files{"demo": "dart_library"},
				},
				{Remove: []string{"pubspec.yaml", "lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": "dart_package_metadata"}},
				{Remove: []string{"../../x/BUILD.bazel"}, Want: files{"pubspec-metadata": ""}},
			},
		},
		{
			name: "an app goes with its entry point", lang: "swift",
			steps: []fixture.Step{
				{Write: files{"Demo.swift": "import UIKit\n@main\nclass A: UIResponder, UIApplicationDelegate {}\n"}, Want: files{"demo": "swift_library", "demo_app": "apple_ios_app"}},
				{Write: files{"Demo.swift": "import UIKit\nclass A: UIResponder {}\n"}, Want: files{"demo": "swift_library", "demo_app": ""}},
				{Write: files{"Demo.swift": "import UIKit\n@main\nclass A: UIResponder, UIApplicationDelegate {}\n"}, Want: files{"demo_app": "apple_ios_app"}},
				{Remove: []string{"Demo.swift"}, Want: files{"demo": "", "demo_app": ""}},
			},
		},
		{
			name: "an app with an entry of its own stays", lang: "swift",
			build: "apple_ios_app(\n    name = \"demo_app\",\n    entry = \":main\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"Demo.swift": "import UIKit\n@main\nclass A: UIResponder, UIApplicationDelegate {}\n"}, Want: files{"demo_app.entry": "\":main\""}},
				{Remove: []string{"Demo.swift"}, Want: files{"demo": "", "demo_app.entry": "\":main\""}},
			},
		},
		{
			name: "an app with attributes of its own stays", lang: "swift",
			build: "apple_ios_app(\n    name = \"demo_app\",\n    bundle_id = \"com.mine.demo\",\n    entry = \":demo\",\n    platforms = [\"ios_sim_arm64\"],\n    version = \"1.0\",\n)\n",
			steps: []fixture.Step{{Write: files{"Demo.swift": "import UIKit\nclass A: UIResponder {}\n"}, Want: files{"demo": "swift_library", "demo_app.entry": "\":demo\""}}},
		},
		{
			name: "an app of a library in another language stays", lang: "swift",
			build: "objc_library(\n    name = \"demo\",\n    srcs = [\"main.m\"],\n)\n\napple_ios_app(\n    name = \"demo_app\",\n    entry = \":demo\",\n)\n",
			steps: []fixture.Step{{Write: files{"main.m": ""}, Want: files{"demo_app": "apple_ios_app"}}},
		},
		{
			name: "an app test runs the test library in its deps", lang: "swift", rel: "Tests/DemoTests",
			build: "swift_library(\n    name = \"tests\",\n    testonly = True,\n    srcs = [\"DemoTests.swift\"],\n)\n\napple_ios_app_test(\n    name = \"app_test\",\n    app = \":app\",\n    deps = [\"//Tests/DemoTests:tests\"],\n)\n",
			steps: []fixture.Step{{Write: files{"DemoTests.swift": "import XCTest\nfinal class DemoTests: XCTestCase {}\n"}, Want: files{"tests": "swift_library", "demo_tests": ""}}},
		},
		{
			name: "a test library that no app test runs gets a test", lang: "swift", rel: "Tests/DemoTests",
			build: "swift_library(\n    name = \"tests\",\n    testonly = True,\n    srcs = [\"DemoTests.swift\"],\n)\n\n",
			steps: []fixture.Step{{Write: files{"DemoTests.swift": "import XCTest\nfinal class DemoTests: XCTestCase {}\n"}, Want: files{"tests": "swift_library", "demo_tests": "swift_test"}}},
		},
		{
			name: "a test beside the app test that runs its source stays", lang: "swift", rel: "Tests/DemoTests",
			build: "swift_library(\n    name = \"tests\",\n    testonly = True,\n    srcs = [\"DemoTests.swift\"],\n)\n\napple_ios_app_test(\n    name = \"app_test\",\n    app = \":app\",\n    deps = [\"//Tests/DemoTests:tests\"],\n)\n\nswift_test(\n    name = \"demo_tests\",\n    srcs = [\"DemoTests.swift\"],\n)\n",
			steps: []fixture.Step{{Write: files{"DemoTests.swift": "import XCTest\nfinal class DemoTests: XCTestCase {}\n"}, Want: files{"tests": "swift_library", "demo_tests": "swift_test"}}},
		},
		{
			name: "a hand-written npm package outside a workspace stays", lang: "javascript",
			build: "npm_package(\n    name = \"pkg\",\n    srcs = [\"package.json\", \":a\"],\n)\n",
			steps: []fixture.Step{{Write: files{"package.json": "{}\n", "a.js": "export const a = 1;\n"}, Want: files{"a": "javascript_library", "pkg.srcs": `["package.json",":a"]`}}},
		},
		{
			name: "an npm package that lists no package.json stays", lang: "javascript",
			build: "npm_package(\n    name = \"pkg\",\n    srcs = [\":a\"],\n)\n",
			steps: []fixture.Step{{Write: files{"a.js": "export const a = 1;\n"}, Want: files{"a": "javascript_library", "pkg.srcs": `[":a"]`}}},
		},
		{
			name: "a config of another file stays", lang: "typescript",
			build: "typescript_config(\n    name = \"tsconfig\",\n    src = \"tsconfig.app.json\",\n    deps = [\"//x:tsconfig\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tsconfig.app.json": "{}\n"}, Want: files{"tsconfig.src": "\"tsconfig.app.json\"", "tsconfig.deps": `["//x:tsconfig"]`}},
			},
		},
		{
			name: "rules move to the config above when theirs is deleted", lang: "typescript",
			build: "typescript_binary(\n    name = \"tool\",\n    srcs = [\"src/tool.ts\"],\n    main = \"src/tool.ts\",\n    tsconfig = \":tsconfig\",\n)\n\ntypescript_binary(\n    name = \"other\",\n    srcs = [\"src/tool.ts\"],\n    main = \"src/tool.ts\",\n    tsconfig = \":special\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "tsconfig.json": "{\"extends\": \"../../tsconfig.json\"}\n", "a.ts": "export const a = 1;\n", "src/tool.ts": "export {};\n"},
					Want:  files{"tsconfig.deps": `["//:tsconfig"]`, "a.tsconfig": `":tsconfig"`},
				},
				{Remove: []string{"tsconfig.json"}, Want: files{"tsconfig": "", "a.tsconfig": "", "tool.tsconfig": "", "other.tsconfig": `":special"`}},
				{Remove: []string{"a.ts"}, Want: files{"a": "", "tool": "typescript_binary"}},
			},
		},
		{
			name: "rules leave the deleted config of a package above", lang: "typescript",
			build: "typescript_library(\n    name = \"a\",\n    srcs = [\"a.ts\"],\n    declaration = True,\n    tsconfig = \"//pkg:tsconfig\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "../tsconfig.json": "{}\n", "a.ts": "export const a = 1;\n", "../BUILD.bazel": "typescript_config(\n    name = \"tsconfig\",\n    src = \"tsconfig.json\",\n    visibility = [\"//visibility:public\"],\n)\n"},
					Want:  files{"a.tsconfig": `"//pkg:tsconfig"`},
				},
				{Remove: []string{"../tsconfig.json"}, Want: files{"a": "typescript_library", "a.tsconfig": ""}},
			},
		},
		{
			name: "a config with no config above goes with its file", lang: "typescript",
			steps: []fixture.Step{
				{Write: files{"tsconfig.json": "{}\n", "a.ts": "export const a = 1;\n"}, Want: files{"tsconfig": "typescript_config", "a": "typescript_library"}},
				{Remove: []string{"tsconfig.json", "a.ts"}, Want: files{"tsconfig": "", "a": ""}},
			},
		},
		{
			name: "a config that someone changed stays without its file", lang: "typescript",
			build: "typescript_config(\n    name = \"tsconfig\",\n    testonly = True,\n    src = \"tsconfig.json\",\n)\n",
			steps: []fixture.Step{{Want: files{"tsconfig.src": `"tsconfig.json"`}}},
		},
		{
			name: "the npm package goes with package.json", lang: "javascript",
			steps: []fixture.Step{
				{
					Write: files{"../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.js": "export const a = 1;\n"},
					Want:  files{"pkg": "npm_package", "pkg.srcs": `["package.json",":a"]`},
				},
				{Remove: []string{"package.json"}, Want: files{"a": "javascript_library", "pkg": ""}},
			},
		},
		{
			name: "a changed npm package stays without package.json", lang: "javascript",
			steps: []fixture.Step{
				{
					Write: files{"../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.js": "export const a = 1;\n"},
					Want:  files{"pkg": "npm_package", "pkg.srcs": `["package.json",":a"]`},
				},
				{Replace: `name = "pkg",`, New: `name = "pkg", tags = ["manual"],`, Remove: []string{"package.json"}, Want: files{"a": "javascript_library", "pkg": "npm_package"}, Broken: []string{`npm_package "pkg" in pkg/demo/BUILD.bazel is broken: pkg/demo/package.json does not exist; fix or delete the target`}},
			},
		},
		{
			name: "the npm package goes with package.json", lang: "typescript",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.ts": "export const a = 1;\n"},
					Want:  files{"pkg": "npm_package", "pkg.srcs": `["package.json",":a"]`},
				},
				{Remove: []string{"package.json"}, Want: files{"a": "typescript_library", "pkg": ""}},
			},
		},
		{
			name: "an npm package drops the label of a folder that was renamed", lang: "javascript",
			build: "npm_package(\n    name = \"pkg\",\n    srcs = [\"package.json\", \":a\", \"@demo_repo//pkg/demo/before:b\"],\n)\n",
			steps: []fixture.Step{{Write: files{"../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.js": "export const a = 1;\n"}, Want: files{"pkg.srcs": `["package.json",":a"]`}}},
		},
		{
			name: "a tsconfig of a folder that was renamed goes", lang: "typescript",
			build: "typescript_library(\n    name = \"a\",\n    srcs = [\"a.ts\"],\n    tsconfig = \"@demo_repo//pkg/before:tsconfig\",\n)\n",
			steps: []fixture.Step{{Write: files{"../../tsconfig.json": "{}\n", "a.ts": "export const a = 1;\n"}, Want: files{"a.tsconfig": ""}}},
		},
		{
			name: "a changed npm package stays without package.json", lang: "typescript",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "../../pnpm-lock.yaml": "lockfileVersion: '9.0'\n", "../../pnpm-workspace.yaml": "packages:\n  - pkg/*\n", "package.json": "{}\n", "a.ts": "export const a = 1;\n"},
					Want:  files{"pkg": "npm_package", "pkg.srcs": `["package.json",":a"]`},
				},
				{Replace: `name = "pkg",`, New: `name = "pkg", tags = ["manual"],`, Remove: []string{"package.json"}, Want: files{"a": "typescript_library", "pkg": "npm_package"}, Broken: []string{`npm_package "pkg" in pkg/demo/BUILD.bazel is broken: pkg/demo/package.json does not exist; fix or delete the target`}},
			},
		},
		{
			name: "bindings follow the options and services of a schema", lang: "protobuf",
			steps: []fixture.Step{
				{
					Write: files{
						"../../MODULE.bazel": "bazel_dep(name = \"rules_go\")\nbazel_dep(name = \"rules_java\")\nbazel_dep(name = \"grpc-java\")\n",
						"user.proto":         "syntax = \"proto3\";\npackage user;\noption go_package = \"example.com/user\";\nservice Users {}\n",
					},
					Want: files{"demo_proto": "protobuf_library", "demo_go_proto.grpc": "True", "demo_java_proto": "java_proto_library", "demo_java_grpc": "java_grpc_library"},
				},
				{
					Write: files{"user.proto": "syntax = \"proto3\";\npackage user;\noption go_package = \"example.com/user\";\n"},
					Want:  files{"demo_go_proto": "go_proto_library", "demo_go_proto.grpc": "", "demo_java_proto": "java_proto_library", "demo_java_grpc": ""},
				},
				{
					Write: files{"user.proto": "syntax = \"proto3\";\npackage user;\n"},
					Want:  files{"demo_proto": "protobuf_library", "demo_go_proto": "", "demo_java_proto": "java_proto_library"},
				},
				{
					Write:  files{"account.proto": "syntax = \"proto3\";\npackage user;\n"},
					Remove: []string{"user.proto"},
					Want:   files{"demo_proto.srcs": `["account.proto"]`, "demo_java_proto": "java_proto_library"},
				},
				{Remove: []string{"account.proto"}, Want: files{"demo_proto": "", "demo_java_proto": ""}},
			},
		},
		{
			name: "a changed binding outlives its schema", lang: "protobuf",
			steps: []fixture.Step{
				{
					Write: files{"../../MODULE.bazel": "bazel_dep(name = \"rules_java\")\nbazel_dep(name = \"aspect_rules_ts\")\n", "user.proto": "syntax = \"proto3\";\npackage user;\n"},
					Want:  files{"demo_proto": "protobuf_library", "demo_java_proto": "java_proto_library", "demo_proto_ts": "typescript_proto_library"},
				},
				{Replace: "name = \"demo_java_proto\",", New: "name = \"demo_java_proto\",\n    tags = [\"manual\"],", Want: files{"demo_java_proto": "java_proto_library"}},
				{
					Replace: "name = \"demo_proto_ts\",", New: "name = \"demo_proto_ts\",\n    tags = [\"manual\"],",
					Remove: []string{"user.proto"}, Want: files{"demo_proto": "", "demo_java_proto": "java_proto_library", "demo_proto_ts": "typescript_proto_library"},
				},
			},
		},
		{
			name: "a binary follows its renamed entry point", lang: "javascript",
			build: "javascript_binary(\n    name = \"main_bin\",\n    data = [\":old\"],\n    main = \"main.js\",\n    node_modules = \"//:node_modules\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.js": "export {};\n"}, Want: files{"main_bin.main": `"main.js"`, "main_bin.data": `[":main"]`, "main_bin.node_modules": `"//:node_modules"`}},
				{Write: files{"main.mjs": "export {};\n"}, Remove: []string{"main.js"}, Want: files{"main.srcs": `["main.mjs"]`, "main_bin.main": `"main.mjs"`, "main_bin.data": `[":main"]`}},
			},
		},
		{
			name: "a binary keeps an entry point of its own", lang: "javascript",
			build: "javascript_binary(\n    name = \"main_bin\",\n    data = [\":cli\", \":main\"],\n    main = \"cli.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.js": "export {};\n", "cli.js": "export {};\n"}, Want: files{"main_bin.main": `"cli.js"`, "main_bin.data": `[":cli",":main"]`}},
				{Replace: `main = "cli.js"`, New: `main = "//x:made.js"`, Want: files{"main_bin.main": `"//x:made.js"`, "main_bin.data": `[":cli",":main"]`}},
				{Replace: `main = "//x:made.js"`, New: `main = "src/main.js"`, Write: files{"src/main.js": "export {};\n"}, Want: files{"main_bin.main": `"src/main.js"`, "main_bin.data": `[":cli",":main"]`}},
				{Remove: []string{"src/main.js"}, Want: files{"main_bin.main": `"main.js"`, "main_bin.data": `[":main"]`}},
			},
		},
		{
			name: "a binary leaves a deleted entry point of its own", lang: "javascript",
			build: "javascript_binary(\n    name = \"main_bin\",\n    data = [\":cli\", \":main\"],\n    main = \"cli.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.js": "export {};\n", "cli.js": "export {};\n"}, Want: files{"main_bin.main": `"cli.js"`}},
				{Remove: []string{"cli.js"}, Want: files{"cli": "", "main_bin.main": `"main.js"`, "main_bin.data": `[":main"]`}},
			},
		},
		{
			name: "a binary goes with the last entry point", lang: "javascript",
			build: "javascript_binary(\n    name = \"main_bin\",\n    data = [\":cli\"],\n    main = \"cli.js\",\n)\n\njavascript_binary(\n    name = \"other_bin\",\n    data = [\":cli\"],\n    main = \"cli.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"cli.js": "export {};\n"}, Want: files{"main_bin.main": `"cli.js"`}},
				{Remove: []string{"cli.js"}, Want: files{"cli": "", "main_bin": "", "other_bin": ""}},
			},
		},
		{
			name: "a changed binary outlives its entry point", lang: "javascript",
			build: "javascript_binary(\n    name = \"main_bin\",\n    data = [\":cli\", \":main\"],\n    args = [\"--port=1\"],\n    main = \"cli.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.js": "export {};\n", "cli.js": "export {};\n"}, Want: files{"main_bin.main": `"cli.js"`}},
				{Remove: []string{"cli.js"}, Broken: []string{"javascript_binary \"main_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/cli.js does not exist; fix or delete the target"}, Want: files{"cli": "", "main_bin.main": `"cli.js"`, "main_bin.args": `["--port=1"]`}},
			},
		},
		{
			name: "a binary leaves a deleted entry point of its own", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"cli.ts\"],\n    main = \"cli.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export {};\n", "cli.ts": "export {};\n"}, Want: files{"main_bin.main": `"cli.ts"`}},
				{Remove: []string{"cli.ts"}, Want: files{"cli": "", "main_bin.srcs": `["main.ts"]`, "main_bin.main": `"main.ts"`}},
				{Replace: "srcs = [\"main.ts\"],\n    isolated_typecheck = False,\n    main = \"main.ts\"", New: "srcs = [\"cli.ts\"],\n    isolated_typecheck = False,\n    main = \"cli.ts\"", Write: files{"cli.ts": "export {};\n"}, Want: files{"main_bin.main": `"cli.ts"`}},
				{Remove: []string{"cli.ts", "main.ts"}, Want: files{"cli": "", "main_bin": ""}},
			},
		},
		{
			name: "a binary leaves a deleted entry point of its own", lang: "python",
			build: "python_binary(\n    name = \"main_bin\",\n    main = \"cli.py\",\n    deps = [\":cli\", \":main\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.py": "print(1)\n", "cli.py": ""}, Want: files{"main_bin.main": `"cli.py"`}, Notices: []string{`python_binary "main_bin" in pkg/demo/BUILD.bazel lists :main in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}},
				{Remove: []string{"cli.py"}, Want: files{"cli": "", "main_bin.main": `"main.py"`, "main_bin.deps": `[":main"]`}},
				{Remove: []string{"main.py"}, Want: files{"main": "", "main_bin": ""}},
			},
		},
		{
			name: "a program gets its binary and takes it along", lang: "javascript",
			steps: []fixture.Step{
				{
					Write: files{"tool.js": "#!/usr/bin/env node\nconsole.log(1);\n", "util.js": "export {};\n"},
					Want:  files{"tool": "javascript_library", "tool_bin.main": `"tool.js"`, "tool_bin.data": `[":tool"]`, "util_bin": ""},
				},
				{Remove: []string{"tool.js"}, Want: files{"tool": "", "tool_bin": "", "util": "javascript_library"}},
			},
		},
		{
			name: "a command of a package gets its binary and takes it along", lang: "javascript",
			steps: []fixture.Step{
				{
					Write: files{"package.json": `{"name": "demo", "bin": {"demo": "./tool.js"}}`, "tool.js": "export {};\n"},
					Want:  files{"tool_bin.main": `"tool.js"`},
				},
				{Remove: []string{"tool.js"}, Want: files{"tool": "", "tool_bin": ""}},
			},
		},
		{
			name: "a changed binary of a program stays as written", lang: "javascript",
			build: "javascript_binary(\n    name = \"tool_bin\",\n    data = [\":tool\", \"//x\"],\n    main = \"tool.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.js": "#!/usr/bin/env node\n"}, Want: files{"tool": "javascript_library", "tool_bin.data": `[":tool","//x"]`}},
			},
		},
		{
			name: "a program gets its binary and takes it along", lang: "typescript",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\nconsole.log(1);\n", "util.ts": "export {};\n"},
					Want:  files{"tool": "typescript_library", "tool_bin.library": `":tool"`, "tool_bin.main": `"tool.ts"`, "util_bin": ""},
				},
				{Remove: []string{"tool.ts"}, Want: files{"tool": "", "tool_bin": "", "util": "typescript_library"}},
			},
		},
		{
			name: "an entry point that another file imports is compiled once", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"main.ts\"],\n    main = \"main.ts\",\n    tsconfig = \"//:tsconfig\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "console.log(1);\n"}, Want: files{"main": "", "main_bin.srcs": `["main.ts"]`}},
				{
					Write: files{"use.ts": "import \"./main\";\n"},
					Want:  files{"main.srcs": `["main.ts"]`, "main_bin.library": `":main"`, "main_bin.srcs": "", "main_bin.tsconfig": ""},
				},
				{Remove: []string{"use.ts"}, Want: files{"main": "", "main_bin.library": "", "main_bin.srcs": `["main.ts"]`}},
			},
		},
		{
			name: "an entry point with compile settings of its own keeps them when another file imports it", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"main.ts\"],\n    main = \"main.ts\",\n    tsconfig = \"//x:tsconfig\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export const a = 1;\n"}, Want: files{"main": "", "main_bin.srcs": `["main.ts"]`, "main_bin.tsconfig": `"//x:tsconfig"`}},
				{
					Write:   files{"use.ts": "import { a } from \"./main\";\nexport const b = a;\n"},
					Want:    files{"main": "", "main_bin.library": "", "main_bin.srcs": `["main.ts"]`, "main_bin.tsconfig": `"//x:tsconfig"`},
					Refused: []string{compiledBy("use", "main", "typescript_binary", "main_bin")},
				},
				{Replace: "tsconfig = \"//x:tsconfig\"", New: "transpiler = \"tsc\"", Want: files{"main": "", "main_bin.library": "", "main_bin.srcs": `["main.ts"]`, "main_bin.transpiler": `"tsc"`}, Refused: []string{compiledBy("use", "main", "typescript_binary", "main_bin")}},
			},
		},
		{
			name: "a written binary of a program keeps its compile settings", lang: "typescript",
			build: "typescript_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.ts\"],\n    declaration = False,\n    extends = \"//x:base\",\n    transpiler = \"//x:swc\",\n    tsconfig = \"//x:custom\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n"},
					Want:  files{"tool": "", "tool_bin.srcs": `["tool.ts"]`, "tool_bin.library": "", "tool_bin.declaration": "False", "tool_bin.extends": `"//x:base"`, "tool_bin.transpiler": `"//x:swc"`, "tool_bin.tsconfig": `"//x:custom"`},
				},
			},
		},
		{
			name: "a program in a kept library of another name runs from it", lang: "typescript",
			build: "typescript_library(\n    name = \"lib\",\n    srcs = [\n        \"tool.ts\",  # keep\n    ],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n"}, Want: files{"tool": "", "lib.srcs": `["tool.ts",#keep]`, "tool_bin.library": `":lib"`, "tool_bin.main": `"tool.ts"`}},
				{Remove: []string{"tool.ts"}, Want: files{"lib": "typescript_library", "tool_bin": ""}},
			},
		},
		{
			name: "a program in a kept library of another name runs from it", lang: "javascript",
			build: "javascript_library(\n    name = \"lib\",\n    srcs = [\n        \"tool.js\",  # keep\n    ],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.js": "#!/usr/bin/env node\n"}, Want: files{"tool": "", "lib.srcs": `["tool.js",#keep]`, "tool_bin.data": `[":lib"]`, "tool_bin.main": `"tool.js"`}},
				{Remove: []string{"tool.js"}, Want: files{"lib": "javascript_library", "tool_bin": ""}},
			},
		},
		{
			name: "a renamed binary stays until its program goes", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"serve.ts\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "serve.ts": "#!/usr/bin/env node\n"}, Want: files{"server.srcs": `["serve.ts"]`, "serve": "", "serve_bin": ""}},
				{Write: files{"serve.ts": "export const s = 1;\n"}, Want: files{"server.srcs": `["serve.ts"]`, "serve": ""}},
				{Write: files{"use.ts": "import { s } from \"./serve\";\nexport const t = s;\n"}, Want: files{"server.srcs": `["serve.ts"]`, "serve": "", "use": "typescript_library"}, Refused: []string{compiledBy("use", "serve", "typescript_binary", "server")}},
				{Remove: []string{"serve.ts"}, Want: files{"server": "", "use": "typescript_library"}, Refused: []string{unresolved("use", "serve", "")}},
			},
		},
		{
			name: "a file that a binary compiles beside its program cannot be imported", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"main.ts\", \"util.ts\"],\n    main = \"main.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "../../package.json": `{"devDependencies": {"jest-cli": "1", "jest-junit": "1"}}`, "main.ts": "import { a } from \"./util\";\nconsole.log(a);\n", "util.ts": "export const a = 1;\n"}, Want: files{"util": ""}},
				{Write: files{"util.test.ts": "import { a } from \"./util\";\na;\n"}, Want: files{"util": ""}, Refused: []string{compiledBy("util_test", "util", "typescript_binary", "server")}},
				{
					Replace: "srcs = [\n        \"main.ts\",\n        \"util.ts\",\n    ],", New: "srcs = [\"main.ts\"],\n    deps = [\":util\"],",
					Want: files{"util": "typescript_library", "server.srcs": `["main.ts"]`, "server.deps": `[":util"]`},
				},
			},
		},
		{
			name: "an imported program that a binary compiles gets no library", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"main.ts\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export const a = 1;\n", "use.ts": "import { a } from \"./main\";\nexport const b = a;\n"}, Want: files{"server.srcs": `["main.ts"]`, "main": "", "main_bin": "", "use": "typescript_library"}, Refused: []string{compiledBy("use", "main", "typescript_binary", "server")}},
			},
		},
		{
			name: "a written library of a file that a binary compiles stays", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"serve.ts\"],\n)\n\ntypescript_library(\n    name = \"serve\",\n    srcs = [\"serve.ts\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "serve.ts": "#!/usr/bin/env node\n"}, Want: files{"server.srcs": `["serve.ts"]`, "serve.srcs": `["serve.ts"]`, "serve_bin": ""}},
			},
		},
		{
			name: "written data of a deleted binary is named", lang: "javascript",
			build: "javascript_binary(\n    name = \"server\",\n    data = [\":tool\", \"//lib:cfg\", \"//lib:log\"],\n    main = \"tool.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.js": "#!/usr/bin/env node\n"}, Want: files{"server.data": `[":tool","//lib:cfg","//lib:log"]`}},
				{
					Write: files{"web.js": "#!/usr/bin/env node\n"}, Remove: []string{"tool.js"},
					Want: files{"server": "", "web_bin.main": `"web.js"`},
					Lost: []string{"javascript_binary \"server\" is deleted from pkg/demo/BUILD.bazel, and no program generated there has its data //lib:cfg, //lib:log; add them to the new target if it needs them"},
				},
			},
		},
		{
			name: "deps that the library of a new program has are not lost", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"tool.ts\"],\n    deps = [\"//lib:cfg\", \"//lib:log\"],\n)\n\ntypescript_library(\n    name = \"web\",\n    srcs = [\"web.ts\"],\n    deps = [\n        \"//lib:cfg\",  # keep\n    ],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n", "web.ts": "export {};\n"}, Want: files{"server.deps": `["//lib:cfg","//lib:log"]`}},
				{
					Write: files{"web.ts": "#!/usr/bin/env node\n"}, Remove: []string{"tool.ts"},
					Want: files{"server": "", "web_bin.library": `":web"`, "web.deps": `["//lib:cfg",#keep]`},
					Lost: []string{"typescript_binary \"server\" is deleted from pkg/demo/BUILD.bazel, and no program generated there has its deps //lib:log; add them to the new target if it needs them"},
				},
			},
		},
		{
			name: "a binary with a glob outlives its program", lang: "typescript",
			build: "typescript_binary(\n    name = \"tool_bin\",\n    srcs = glob([\"*.ts\"]),\n    main = \"tool.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n", "util.ts": "export {};\n"}, Want: files{"tool_bin.srcs": `glob(["*.ts"])`, "tool": "", "util": ""}},
				{Remove: []string{"tool.ts"}, Broken: []string{"typescript_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.ts does not exist; fix or delete the target"}, Want: files{"tool_bin.srcs": `glob(["*.ts"])`}},
			},
		},
		{
			name: "a binary of a file that TypeScript compiles stays", lang: "javascript",
			build: "typescript_library(\n    name = \"lib\",\n    srcs = [\"tool.ts\"],\n)\n\njavascript_binary(\n    name = \"tool_bin\",\n    data = [\":lib\"],\n    main = \"tool.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.ts": "export {};\n"}, Want: files{"tool_bin.main": `"tool.js"`, "tool_bin.data": `[":lib"]`}},
				{Remove: []string{"tool.ts"}, Want: files{"tool_bin": ""}},
			},
		},
		{
			name: "a program in a binary of another name gets no library that compiles it again", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\"tool.ts\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n"}, Want: files{"server.srcs": `["tool.ts"]`, "tool": "", "tool_bin": ""}},
			},
		},
		{
			name: "a changed binary of a program stays as written", lang: "typescript",
			build: "typescript_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.ts\", \"util.ts\"],\n    main = \"tool.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n", "util.ts": "export {};\n"}, Want: files{"tool_bin.srcs": `["tool.ts","util.ts"]`, "tool": "", "util": ""}},
			},
		},
		{
			name: "a binary that names its program as a label covers it", lang: "javascript",
			build: "javascript_binary(\n    name = \"server\",\n    data = [\":tool\"],\n    main = \":tool.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.js": "#!/usr/bin/env node\n"}, Want: files{"tool": "javascript_library", "server.main": `":tool.js"`, "tool_bin": ""}},
			},
		},
		{
			name: "a binary of a file that is no program stays", lang: "javascript",
			steps: []fixture.Step{
				{Write: files{"tool.js": "#!/usr/bin/env node\n"}, Want: files{"tool_bin.main": `"tool.js"`}},
				{Write: files{"tool.js": "export {};\n"}, Want: files{"tool": "javascript_library", "tool_bin.main": `"tool.js"`}},
			},
		},
		{
			name: "a binary that names its program as a label covers it", lang: "typescript",
			build: "typescript_binary(\n    name = \"server\",\n    srcs = [\":tool.ts\"],\n    main = \":tool.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n"}, Want: files{"server.main": `":tool.ts"`, "tool": "", "tool_bin": ""}},
			},
		},
		{
			name: "a binary of a file that is no program stays", lang: "typescript",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tool.ts": "#!/usr/bin/env node\n"}, Want: files{"tool_bin.library": `":tool"`}},
				{Write: files{"tool.ts": "export {};\n"}, Want: files{"tool": "typescript_library", "tool_bin.library": `":tool"`}},
			},
		},
		{
			name: "a program gets its binary with the files it includes and takes it along", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "rows() = 1\n"}, Want: files{"tool_bin.srcs": `["rows.jl","tool.jl"]`, "tool_bin.main": `"tool.jl"`, "rows_bin": ""}},
				{Write: files{"tool.jl": "(@main)(args) = 0\n"}, Remove: []string{"rows.jl"}, Want: files{"tool_bin.srcs": `["tool.jl"]`}},
				{Write: files{"other.jl": "(@main)(args) = 0\n"}, Remove: []string{"tool.jl"}, Want: files{"tool_bin": "", "other_bin.srcs": `["other.jl"]`}},
			},
		},
		{
			name: "a program that includes another file swaps it in its binary", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "rows() = 1\n"}, Want: files{"tool_bin.srcs": `["rows.jl","tool.jl"]`}},
				{Write: files{"tool.jl": "include(\"table.jl\")\n(@main)(args) = 0\n", "table.jl": "table() = 1\n"}, Want: files{"tool_bin.srcs": `["table.jl","tool.jl"]`, "tool_bin.main": `"tool.jl"`}},
			},
		},
		{
			name: "a binary keeps a deleted file that its program still includes", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "include(\"table.jl\")\n", "table.jl": "table() = 1\n"}, Want: files{"tool_bin.srcs": `["rows.jl","table.jl","tool.jl"]`}},
				{Remove: []string{"table.jl"}, Broken: []string{"julia_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: pkg/demo/rows.jl includes pkg/demo/table.jl, which does not exist; fix or delete the target"}, Want: files{"tool_bin.srcs": `["rows.jl","table.jl","tool.jl"]`}},
				{Write: files{"rows.jl": "rows() = 1\n"}, Want: files{"tool_bin.srcs": `["rows.jl","tool.jl"]`}},
			},
		},
		{
			name: "a binary without the missing file its program includes is not broken", lang: "julia",
			build: "julia_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.jl\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "isfile(\"local.jl\") && include(\"local.jl\")\n(@main)(args) = 0\n"}, Want: files{"tool_bin.srcs": `["tool.jl"]`}},
			},
		},
		{
			name: "a deleted julia binary names the deps that no other program has", lang: "julia",
			build: "julia_binary(\n    name = \"server\",\n    srcs = [\"serve.jl\"],\n    deps = [\"//lib:Cfg\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"serve.jl": "(@main)(args) = 0\n"}, Want: files{"server.deps": `["//lib:Cfg"]`}},
				{
					Write: files{"other.jl": "(@main)(args) = 0\n"}, Remove: []string{"serve.jl"}, Want: files{"server": "", "other_bin": "julia_binary"},
					Lost: []string{"julia_binary \"server\" is deleted from pkg/demo/BUILD.bazel, and no program generated there has its deps //lib:Cfg; add them to the new target if it needs them"},
				},
			},
		},
		{
			name: "a source marked with keep stays in the binary", lang: "julia",
			build: "julia_binary(\n    name = \"tool_bin\",\n    srcs = [\n        \"extra.jl\",  # keep\n        \"tool.jl\",\n    ],\n    main = \"tool.jl\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "rows() = 1\n", "extra.jl": "extra() = 1\n"}, Want: files{"tool_bin.srcs": `["extra.jl",#keep"rows.jl","tool.jl"]`}},
			},
		},
		{
			name: "a changed binary outlives its program", lang: "julia",
			build: "julia_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.jl\"],\n    args = [\"--fast\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "rows() = 1\n"}, Want: files{"tool_bin.args": `["--fast"]`, "tool_bin.srcs": `["rows.jl","tool.jl"]`}},
				{Remove: []string{"tool.jl"}, Broken: []string{"julia_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.jl does not exist; fix or delete the target"}, Want: files{"tool_bin.srcs": `["rows.jl","tool.jl"]`}},
				{Remove: []string{"rows.jl"}, Broken: []string{"julia_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.jl does not exist; fix or delete the target"}, Want: files{"tool_bin.srcs": `["rows.jl","tool.jl"]`}},
			},
		},
		{
			name: "a binary with a glob outlives its program", lang: "julia",
			build: "julia_binary(\n    name = \"tool_bin\",\n    srcs = glob([\"*.jl\"]),\n    main = \"tool.jl\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "(@main)(args) = 0\n", "rows.jl": "rows() = 1\n"}, Want: files{"tool_bin.srcs": `glob(["*.jl"])`}},
				{Remove: []string{"tool.jl"}, Broken: []string{"julia_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.jl does not exist; fix or delete the target"}, Want: files{"tool_bin.srcs": `glob(["*.jl"])`}},
			},
		},
		{
			name: "a binary marked with keep outlives its program", lang: "julia",
			build: "# keep\njulia_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.jl\"],\n)\n",
			steps: []fixture.Step{{Want: files{"tool_bin.srcs": `["tool.jl"]`}, Broken: []string{"julia_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.jl does not exist; fix or delete the target"}}},
		},
		{
			name: "a renamed binary stays until its program goes", lang: "julia",
			build: "julia_binary(\n    name = \"server\",\n    srcs = [\"serve.jl\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"serve.jl": "(@main)(args) = 0\n"}, Want: files{"server.srcs": `["serve.jl"]`, "serve_bin": ""}},
				{Write: files{"serve.jl": "serve() = 0\n"}, Want: files{"server.srcs": `["serve.jl"]`}},
				{Remove: []string{"serve.jl"}, Want: files{"server": ""}},
			},
		},
		{
			name: "a binary that names its program as a label covers it", lang: "julia",
			build: "julia_binary(\n    name = \"server\",\n    srcs = [\":tool.jl\"],\n    main = \":tool.jl\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "(@main)(args) = 0\n"}, Want: files{"server.main": `":tool.jl"`, "tool_bin": ""}},
			},
		},
		{
			name: "a binary of a file that is no program stays", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"tool.jl": "(@main)(args) = 0\n"}, Want: files{"tool_bin.srcs": `["tool.jl"]`}},
				{Write: files{"tool.jl": "println(1)\n"}, Want: files{"tool_bin.srcs": `["tool.jl"]`}},
			},
		},
		{
			name: "a file that another program included gets a binary when that program goes", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"app.jl": "include(\"rows.jl\")\n(@main)(args) = 0\n", "rows.jl": "rows() = 1\n"}, Want: files{"app_bin.srcs": `["app.jl","rows.jl"]`}},
				{Write: files{"rows.jl": "(@main)(args) = 0\n"}, Remove: []string{"app.jl"}, Want: files{"app_bin": "", "rows_bin.srcs": `["rows.jl"]`}},
			},
		},
		{
			name: "a binary for a script without an entry point stays", lang: "julia",
			build: "julia_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.jl\"],\n    deps = [\"//lib:Lib\"],\n)\n",
			steps: []fixture.Step{{Write: files{"tool.jl": "println(1)\n"}, Want: files{"tool_bin.deps": `["//lib:Lib"]`}}},
		},
		{
			name: "a program gets its binary and takes it along", lang: "perl",
			steps: []fixture.Step{
				{Write: files{"tool.pl": "print 1;\n", "Util.pm": "1;\n"}, Want: files{"tool_bin.srcs": `["tool.pl"]`, "Util_bin": ""}},
				{Write: files{"other.pl": "print 2;\n"}, Remove: []string{"tool.pl"}, Want: files{"tool_bin": "", "other_bin.srcs": `["other.pl"]`}},
			},
		},
		{
			name: "a changed binary outlives its program", lang: "perl",
			build: "perl_binary(\n    name = \"tool_bin\",\n    srcs = [\"tool.pl\"],\n    args = [\"--fast\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.pl": "print 1;\n"}, Want: files{"tool_bin.args": `["--fast"]`}},
				{Remove: []string{"tool.pl"}, Want: files{"tool_bin.srcs": `["tool.pl"]`}, Broken: []string{"perl_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.pl does not exist; fix or delete the target"}},
			},
		},
		{
			name: "a program gets its binary and takes it along", lang: "python",
			steps: []fixture.Step{
				{
					Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n", "util.py": "X = 1\n"},
					Want:  files{"tool_bin.main": `"tool.py"`, "tool_bin.deps": `[":tool"]`, "util_bin": ""},
				},
				{Remove: []string{"tool.py"}, Want: files{"tool": "", "tool_bin": "", "util": "python_library"}},
			},
		},
		{
			name: "a program of a package gets its binary and takes it along", lang: "python",
			steps: []fixture.Step{
				{
					Write: files{"__init__.py": "", "tool.py": "import sys\n\n\ndef main():\n    return 0\n\n\nsys.exit(main())\n"},
					Want:  files{"tool_bin.main": `"tool.py"`, "tool_bin.deps": `[":demo"]`},
				},
				{Remove: []string{"tool.py"}, Want: files{"tool_bin": "", "demo": "python_library"}},
			},
		},
		{
			name: "a changed binary of a program stays as written", lang: "python",
			build: "python_binary(\n    name = \"tool_bin\",\n    main = \"tool.py\",\n    deps = [\":tool\", \"//x\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"tool": "python_library", "tool_bin.deps": `[":tool","//x"]`}},
			},
		},
		{
			name: "a file that stops being a program keeps its binary until it goes", lang: "python",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"tool_bin.main": `"tool.py"`}},
				{Write: files{"tool.py": "X = 1\n"}, Want: files{"tool": "python_library", "tool_bin.main": `"tool.py"`}},
				{Remove: []string{"tool.py"}, Want: files{"tool": "", "tool_bin": ""}},
			},
		},
		{
			name: "main.py takes the binary of a program that goes", lang: "python",
			steps: []fixture.Step{
				{Write: files{"__init__.py": "", "demo.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"demo_bin.main": `"demo.py"`}},
				{Write: files{"demo.py": "X = 1\n", "main.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"demo_bin.main": `"demo.py"`}},
				{Remove: []string{"demo.py"}, Want: files{"demo_bin.main": `"main.py"`, "demo_bin.deps": `[":demo"]`}},
				{Remove: []string{"main.py"}, Want: files{"demo": "python_library", "demo_bin": ""}},
			},
		},
		{
			name: "a changed binary outlives its program", lang: "python",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"tool_bin.main": `"tool.py"`}},
				{Replace: `main = "tool.py"`, New: "args = [\"--fast\"],\n    main = \"tool.py\"", Want: files{"tool_bin.args": `["--fast"]`}},
				{Write: files{"tool.py": "X = 1\n"}, Want: files{"tool_bin.args": `["--fast"]`, "tool_bin.main": `"tool.py"`}},
				{Remove: []string{"tool.py"}, Want: files{"tool": "", "tool_bin.args": `["--fast"]`}, Broken: []string{"python_binary \"tool_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.py does not exist; fix or delete the target"}},
				{Write: files{"tool.py": "X = 1\n"}, Want: files{"tool": "python_library", "tool_bin.args": `["--fast"]`}},
			},
		},
		{
			name: "a changed binary with other sources outlives its main file", lang: "python",
			build: "python_binary(\n    name = \"srv\",\n    srcs = [\"srv.py\", \"helper.py\"],\n    args = [\"--port=80\"],\n    main = \"srv.py\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"srv.py": "print(1)\n", "helper.py": "X = 1\n"}, Want: files{"srv.main": `"srv.py"`}},
				{
					Write: files{"server.py": "print(1)\n"}, Remove: []string{"srv.py"},
					Want:   files{"srv": "python_binary", "srv.args": `["--port=80"]`, "srv.main": `"srv.py"`},
					Broken: []string{"python_binary \"srv\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/srv.py does not exist; fix or delete the target"},
				},
				{Replace: `main = "srv.py"`, New: `main = "server.py"`, Want: files{"srv.args": `["--port=80"]`, "srv.main": `"server.py"`}},
			},
		},
		{
			name: "a public binary goes with its program", lang: "python",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"tool_bin.main": `"tool.py"`}},
				{Replace: `main = "tool.py"`, New: "main = \"tool.py\",\n    visibility = [\"//visibility:public\"]", Remove: []string{"tool.py"}, Want: files{"tool": "", "tool_bin": ""}},
			},
		},
		{
			name: "written deps of a deleted binary are named once", lang: "python",
			build: "python_binary(\n    name = \"server\",\n    main = \"srv.py\",\n    deps = [\"//lib:cfg\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"srv.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"server.deps": `["//lib:cfg"]`}},
				{
					Write: files{"web.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Remove: []string{"srv.py"},
					Want: files{"server": "", "web_bin.main": `"web.py"`},
					Lost: []string{"python_binary \"server\" is deleted from pkg/demo/BUILD.bazel, and no program generated there has its deps //lib:cfg; add them to the new target if it needs them"},
				},
				{Want: files{"server": "", "web_bin.main": `"web.py"`}},
			},
		},
		{
			name: "a main file that TypeScript compiles is there", lang: "javascript",
			build: "typescript_library(\n    name = \"app\",\n    srcs = [\"app.ts\", \"job.mts\", \"old.cts\", \"view.tsx\"],\n)\n\n" +
				"javascript_binary(\n    name = \"app_bin\",\n    data = [\":app\"],\n    main = \"app.js\",\n)\n\n" +
				"javascript_binary(\n    name = \"job_bin\",\n    data = [\":app\"],\n    main = \"job.mjs\",\n)\n\n" +
				"javascript_binary(\n    name = \"old_bin\",\n    args = [\"--port=1\"],\n    data = [\":app\"],\n    main = \"old.cjs\",\n)\n\n" +
				"javascript_binary(\n    name = \"view_bin\",\n    args = [\"--port=1\"],\n    data = [\":app\"],\n    main = \"view.js\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"app.ts": "", "job.mts": "", "old.cts": "", "view.tsx": ""},
					Want:  files{"app_bin.main": `"app.js"`, "job_bin.main": `"job.mjs"`, "old_bin.main": `"old.cjs"`, "view_bin.main": `"view.js"`},
				},
				{
					Remove: []string{"view.tsx"}, Want: files{"app_bin.main": `"app.js"`, "view_bin.main": `"view.js"`},
					Broken: []string{"javascript_binary \"view_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/view.js does not exist; fix or delete the target"},
				},
			},
		},
		{
			name: "only written deps of a program beside its library are named", lang: "d",
			steps: []fixture.Step{
				{Write: files{"a.d": "module pkg.demo.a;\n", "run.d": "void main() {}\n"}, Want: files{"run.deps": `[":demo"]`}},
				{Replace: `deps = [":demo"]`, New: `deps = [":demo", "//lib:cfg"]`, Want: files{"run.deps": `[":demo","//lib:cfg"]`}},
				{
					Remove: []string{"run.d"}, Want: files{"demo": "d_library", "run": ""},
					Lost: []string{"d_binary \"run\" is deleted from pkg/demo/BUILD.bazel, and no program generated there has its deps //lib:cfg; add them to the new target if it needs them"},
				},
			},
		},
		{
			name: "a renamed binary stays until its program goes", lang: "python",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"tool_bin.main": `"tool.py"`}},
				{Replace: `name = "tool_bin"`, New: `name = "server_bin"`, Want: files{"server_bin.main": `"tool.py"`, "tool_bin": ""}},
				{Write: files{"tool.py": "X = 1\n"}, Want: files{"server_bin.main": `"tool.py"`, "tool_bin": ""}},
				{Remove: []string{"tool.py"}, Want: files{"tool": "", "server_bin": ""}},
			},
		},
		{
			name: "a renamed library keeps the binary named after it until the program goes", lang: "python",
			build: "python_library(\n    name = \"server\",\n    srcs = [\"tool.py\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n"}, Want: files{"server_bin.main": `"tool.py"`, "server_bin.deps": `[":server"]`, "tool_bin": ""}},
				{Write: files{"tool.py": "X = 1\n"}, Want: files{"server": "python_library", "server_bin.main": `"tool.py"`}},
				{Remove: []string{"tool.py"}, Want: files{"server_bin": ""}},
			},
		},
		{
			name: "a written binary of a file that is no program stays", lang: "python",
			build: "python_binary(\n    name = \"job_bin\",\n    main = \"job.py\",\n    deps = [\":job\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"job.py": "print(1)\n"}, Want: files{"job": "python_library", "job_bin.main": `"job.py"`}},
			},
		},
		{
			name: "a written binary with imports of a file that is no program stays", lang: "python",
			build: "python_binary(\n    name = \"tool_bin\",\n    imports = [\".\"],\n    main = \"tool.py\",\n    deps = [\":tool\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.py": "print(1)\n"}, Want: files{"tool": "python_library", "tool_bin.main": `"tool.py"`}},
			},
		},
		{
			name: "the binary of main.py goes with it when the library no longer lists it", lang: "python",
			steps: []fixture.Step{
				{Write: files{"__init__.py": "", "main.py": "print(1)\n", "util.py": "X = 1\n"}, Want: files{"demo_bin.main": `"main.py"`}},
				{Replace: "        \"main.py\",\n", Remove: []string{"main.py"}, Want: files{"demo": "python_library", "demo_bin": ""}},
			},
		},
		{
			name: "the binary of main.py goes with it when the library has a glob", lang: "python",
			build: "python_library(\n    name = \"demo\",\n    srcs = glob([\"*.py\"]),\n)\n",
			steps: []fixture.Step{
				{Write: files{"__init__.py": "", "main.py": "print(1)\n", "util.py": "X = 1\n"}, Want: files{"demo_bin.main": `"main.py"`}},
				{Remove: []string{"main.py"}, Want: files{"demo": "python_library", "demo_bin": ""}},
			},
		},
		{
			name: "a written binary that depends on another library stays", lang: "python",
			build: "python_binary(\n    name = \"tool_bin\",\n    main = \"tool.py\",\n    deps = [\":wrapper\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"tool.py": "if __name__ == \"__main__\":\n    print(1)\n", "wrapper.py": "X = 1\n"}, Want: files{"wrapper": "python_library", "tool_bin.deps": `[":wrapper"]`}, Notices: []string{`python_binary "tool_bin" in pkg/demo/BUILD.bazel lists :wrapper in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}},
				{Want: files{"tool_bin.deps": `[":wrapper"]`}, Notices: []string{`python_binary "tool_bin" in pkg/demo/BUILD.bazel lists :wrapper in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}},
			},
		},
		{
			name: "a source goes beside a macro that writes other files", lang: "javascript",
			build: "load(\"//x:defs.bzl\", \"bundle\")\n\nbundle(name = \"b\")\n",
			steps: []fixture.Step{
				{
					Write: files{"../../x/defs.bzl": "def bundle(name):\n    native.genrule(name = name, outs = [name + \".min.js\"], cmd = \"\")\n", "a.js": "export const a = 1;\n"},
					Want:  files{"a": "javascript_library"},
				},
				{Remove: []string{"a.js"}, Want: files{"a": "", "b": "bundle"}},
			},
		},
		{
			name: "a binary under a comment outlives its entry point", lang: "javascript",
			build: "# Used by release.sh\njavascript_binary(\n    name = \"main_bin\",\n    data = [\":cli\"],\n    main = \"cli.js\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"cli.js": "export {};\n"}, Want: files{"main_bin.main": `"cli.js"`}},
				{Remove: []string{"cli.js"}, Broken: []string{"javascript_binary \"main_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/cli.js does not exist; fix or delete the target"}, Want: files{"cli": "", "main_bin.main": `"cli.js"`}},
			},
		},
		{
			name: "a source that a macro of a macro writes stays, bundle", lang: "javascript",
			build: "load(\"//x:defs.bzl\", \"bundle\")\n\nbundle(name = \"a\")\n\njavascript_library(\n    name = \"a_lib\",\n    srcs = [\"a.map.js\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"../../x/defs.bzl": "def _emit(name, out):\n    native.genrule(name = name, outs = [out, name + \".map.js\"], cmd = \"\")\n\ndef bundle(name):\n    _emit(name = name, out = name + \".js\")\n\ndef bundle_test(name):\n    bundle(name)\n\ndef bundle_binary(name):\n    bundle_test(name = name)\n"},
				Want:  files{"a_lib.srcs": `["a.map.js"]`},
			}},
		},
		{
			name: "a source that a macro of a macro writes stays, bundle_test", lang: "javascript",
			build: "load(\"//x:defs.bzl\", \"bundle_test\")\n\nbundle_test(name = \"a\")\n\njavascript_library(\n    name = \"a_lib\",\n    srcs = [\"a.map.js\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"../../x/defs.bzl": "def _emit(name, out):\n    native.genrule(name = name, outs = [out, name + \".map.js\"], cmd = \"\")\n\ndef bundle(name):\n    _emit(name = name, out = name + \".js\")\n\ndef bundle_test(name):\n    bundle(name)\n\ndef bundle_binary(name):\n    bundle_test(name = name)\n"},
				Want:  files{"a_lib.srcs": `["a.map.js"]`},
			}},
		},
		{
			name: "a source that a macro of a macro writes stays, bundle_binary", lang: "javascript",
			build: "load(\"//x:defs.bzl\", \"bundle_binary\")\n\nbundle_binary(name = \"a\")\n\njavascript_library(\n    name = \"a_lib\",\n    srcs = [\"a.map.js\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"../../x/defs.bzl": "def _emit(name, out):\n    native.genrule(name = name, outs = [out, name + \".map.js\"], cmd = \"\")\n\ndef bundle(name):\n    _emit(name = name, out = name + \".js\")\n\ndef bundle_test(name):\n    bundle(name)\n\ndef bundle_binary(name):\n    bundle_test(name = name)\n"},
				Want:  files{"a_lib.srcs": `["a.map.js"]`},
			}},
		},
		{
			name: "a source that the macro writes stays", lang: "javascript",
			build: "load(\"//x:defs.bzl\", \"bundle\")\n\nbundle(name = \"a\")\n\njavascript_library(\n    name = \"a_lib\",\n    srcs = [\"a.min.js\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"../../x/defs.bzl": "def bundle(name):\n    native.genrule(name = name, outs = [name + \".min.js\"], cmd = \"\")\n"},
				Want:  files{"a_lib.srcs": `["a.min.js"]`},
			}},
		},
		{
			name: "a binary keeps an entry point that is not a string", lang: "javascript",
			build: "MAIN = \"cli.js\"\n\njavascript_binary(\n    name = \"main_bin\",\n    data = [\":main\"],\n    main = MAIN,\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.js": "export {};\n", "cli.js": "export {};\n"}, Want: files{"main": "javascript_library", "main_bin.main": "MAIN"}},
				{Replace: "main = MAIN", New: "main = \"cli\" + \".js\"", Want: files{"main_bin.main": `"cli"+".js"`}},
				{Remove: []string{"main.js"}, Want: files{"main": "", "main_bin.main": `"cli"+".js"`}},
			},
		},
		{
			name: "a binary keeps an entry point that is not a string", lang: "typescript",
			build: "MAIN = \"cli.ts\"\n\ntypescript_binary(\n    name = \"main_bin\",\n    srcs = [\"main.ts\"],\n    main = MAIN,\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export {};\n"}, Want: files{"main_bin.srcs": `["main.ts"]`, "main_bin.main": "MAIN"}},
				{Remove: []string{"main.ts"}, Want: files{"main_bin.srcs": `["main.ts"]`, "main_bin.main": "MAIN"}},
			},
		},
		{
			name: "an entry point that a macro may write counts as there", lang: "javascript",
			build: "bundle(name = \"b\")\n\njavascript_binary(\n    name = \"main_bin\",\n    data = [\":b\", \":main\"],\n    main = \"main.mjs\",\n)\n",
			steps: []fixture.Step{{Write: files{"main.js": "export {};\n"}, Want: files{"main": "javascript_library", "main_bin.main": `"main.mjs"`, "main_bin.data": `[":b",":main"]`}}},
		},
		{
			name: "a package.json that a macro may write counts as there", lang: "javascript",
			build: "manifest(name = \"m\")\n\nnpm_package(\n    name = \"pkg\",\n    srcs = [\"package.json\", \":a\"],\n)\n",
			steps: []fixture.Step{{Write: files{"a.js": "export const a = 1;\n"}, Want: files{"a": "javascript_library", "pkg.srcs": `["package.json",":a"]`}, Broken: []string{`npm_package "pkg" in pkg/demo/BUILD.bazel stays: pkg/demo/package.json does not exist, and dx cannot tell whether a macro writes it; delete the target if none does, or add "# keep" above it`}}},
		},
		{
			name: "an npm package with other files outlives package.json", lang: "typescript",
			build: "npm_package(\n    name = \"pkg\",\n    srcs = [\"package.json\", \"README.md\"],\n)\n",
			steps: []fixture.Step{{Write: files{"README.md": ""}, Want: files{"pkg.srcs": `["README.md","package.json"]`}, Broken: []string{`npm_package "pkg" in pkg/demo/BUILD.bazel is broken: pkg/demo/package.json does not exist; fix or delete the target`}}},
		},
		{
			name: "a binary with a deleted nested entry point is reported", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"src/main.ts\"],\n    data = [\"//pkg/demo/src\"],\n    main = \"src/main.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "src/main.ts": "export {};\n"}},
				{Remove: []string{"src/main.ts"}, Broken: []string{"typescript_binary \"main_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/src/main.ts does not exist; fix or delete the target"}},
			},
		},
		{
			name: "a library with only imported files in data goes with its source", lang: "typescript",
			build: "typescript_library(\n    name = \"theme\",\n    srcs = [\"theme.ts\"],\n    data = [\n        \"theme.css\",\n        \"//styles:imported_files\",\n    ],\n    visibility = [\"//visibility:public\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "theme.ts": "export const theme = 1;\n", "theme.css": "a {}\n"}, Want: files{"theme": "typescript_library"}},
				{Remove: []string{"theme.ts"}, Want: files{"theme": ""}},
			},
		},
		{
			name: "a binary with a deleted nested entry point goes", lang: "python",
			build: "python_binary(\n    name = \"main_bin\",\n    main = \"src/main.py\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/main.py": "print(1)\n"}},
				{Remove: []string{"src/main.py"}, Want: files{"main_bin": ""}},
			},
		},
		{
			name: "a binary with a nested entry point stays", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"src/main.ts\"],\n    main = \"src/main.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "src/main.ts": "export {};\n"}, Want: files{"main_bin.main": `"src/main.ts"`}},
				{Write: files{"main.ts": "export {};\n"}, Want: files{"main_bin.srcs": `["src/main.ts"]`, "main_bin.main": `"src/main.ts"`}},
			},
		},
		{
			name: "a binary keeps an entry point of its own", lang: "python",
			build: "python_binary(\n    name = \"main_bin\",\n    main = \"cli.py\",\n    deps = [\":cli\", \":main\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.py": "", "cli.py": ""}, Want: files{"main_bin.main": `"cli.py"`, "main_bin.deps": `[":cli",":main"]`}, Notices: []string{`python_binary "main_bin" in pkg/demo/BUILD.bazel lists :main in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}},
				{Replace: `main = "cli.py"`, New: `main = "src/main.py"`, Write: files{"src/main.py": ""}, Want: files{"main_bin.main": `"src/main.py"`, "main_bin.deps": `[":cli",":main"]`}, Notices: []string{`python_binary "main_bin" in pkg/demo/BUILD.bazel lists :cli, :main in deps, and none of its sources imports it; "dx check --apply pkg/demo" removes it, a "# keep" comment on the line keeps it`}},
			},
		},
		{
			name: "a binary follows its renamed entry point", lang: "typescript",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export {};\n"}, Want: files{"main_bin.srcs": `["main.ts"]`, "main_bin.main": `"main.ts"`}},
				{Write: files{"main.mts": "export {};\n"}, Remove: []string{"main.ts"}, Want: files{"main_bin.srcs": `["main.mts"]`, "main_bin.main": `"main.mts"`}},
			},
		},
		{
			name: "a binary keeps an entry point of its own", lang: "typescript",
			build: "typescript_binary(\n    name = \"main_bin\",\n    srcs = [\"cli.ts\"],\n    main = \"cli.ts\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "main.ts": "export {};\n", "cli.ts": "export {};\n"}, Want: files{"main_bin.srcs": `["cli.ts"]`, "main_bin.main": `"cli.ts"`}},
				{Replace: `main = "cli.ts"`, New: `visibility = []`, Want: files{"main_bin.srcs": `["cli.ts"]`, "main_bin.main": ""}},
				{Remove: []string{"cli.ts"}, Broken: []string{"typescript_binary \"main_bin\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/cli.ts does not exist; fix or delete the target"}, Want: files{"main_bin.srcs": `["cli.ts"]`, "main_bin.main": ""}},
			},
		},
		{
			name: "a Rust binding goes when the library has no schemas", lang: "flatbuffers",
			steps: []fixture.Step{
				{
					Write: files{"../../MODULE.bazel": "bazel_dep(name = \"rules_cc\")\nbazel_dep(name = \"rules_dx\")\ncargo = use_extension(\"@rules_dx//rust:extensions.bzl\", \"cargo\")\ncargo.from_cargo(name = \"crates\", cargo_lock = \"//:Cargo.lock\", cargo_toml = \"//:Cargo.toml\")\nuse_repo(cargo, \"crates\")\n", "a.fbs": "table A {}\n"},
					Want:  files{"demo_fbs": "flatbuffers_library", "demo_fbs_cc": "flatbuffers_cc_library", "demo_fbs_rust": "flatbuffers_rust_library"},
				},
				{Write: files{"b.fbs": "table B {}\n"}, Want: files{"demo_fbs.srcs": `["a.fbs","b.fbs"]`, "demo_fbs_cc": "flatbuffers_cc_library", "demo_fbs_rust": "flatbuffers_rust_library"}},
				{Replace: "name = \"demo_fbs_cc\",", New: "name = \"demo_fbs_cc\",\n    tags = [\"manual\"],", Remove: []string{"a.fbs", "b.fbs"}, Want: files{"demo_fbs": "", "demo_fbs_cc": "flatbuffers_cc_library", "demo_fbs_rust": ""}},
			},
		},
		{
			name: "an embedded file is renamed beside a shell test", lang: "go", build: shTest,
			steps: []fixture.Step{
				{Write: files{"go.mod": "module example.test/demo\n", "demo.go": "package demo\n\nimport _ \"embed\"\n\n//go:embed a.txt\nvar a string\n", "a.txt": ""}, Want: files{"demo.embedsrcs": `["a.txt"]`}},
				{Write: files{"demo.go": "package demo\n\nimport _ \"embed\"\n\n//go:embed b.txt\nvar b string\n", "b.txt": ""}, Remove: []string{"a.txt"}, Want: files{"demo.embedsrcs": `["b.txt"]`}},
			},
		},
		{
			name: "an embedded file is renamed beside a shell test", lang: "zig", build: shTest,
			steps: []fixture.Step{
				{Write: files{"demo.zig": "const a = @embedFile(\"a.txt\");\n", "a.txt": ""}, Want: files{"demo.extra_srcs": `["a.txt"]`}},
				{Write: files{"demo.zig": "const b = @embedFile(\"b.txt\");\n", "b.txt": ""}, Remove: []string{"a.txt"}, Want: files{"demo.extra_srcs": `["b.txt"]`}},
			},
		},
		{
			name: "an embedded file is renamed beside a shell test", lang: "d", build: shTest,
			steps: []fixture.Step{
				{Write: files{"a.d": "enum t = import(\"a.txt\");\nunittest {}\n", "a.txt": ""}, Want: files{"demo.string_srcs": `["a.txt"]`, "demo_test.string_srcs": `["a.txt"]`}},
				{Write: files{"a.d": "enum t = import(\"b.txt\");\nunittest {}\n", "b.txt": ""}, Remove: []string{"a.txt"}, Want: files{"demo.string_srcs": `["b.txt"]`, "demo_test.string_srcs": `["b.txt"]`}},
				{
					Replace: "    string_srcs = [\"b.txt\"],\n", New: "    string_srcs = [\n        \"b.txt\",\n        \"//x:made.txt\",\n    ],\n",
					Want: files{"demo.string_srcs": `["b.txt","//x:made.txt"]`},
				},
				{Write: files{"a.d": "unittest {}\n"}, Remove: []string{"b.txt"}, Want: files{"demo.string_srcs": `["//x:made.txt"]`, "demo_test.string_srcs": `["//x:made.txt"]`}},
			},
		},
		{
			name: "a test goes with the last unittest, a handwritten binary keeps its source", lang: "d",
			build: "d_binary(\n    name = \"tool\",\n    srcs = [\"run.d\"],\n)\n\nd_test(\n    name = \"by_hand\",\n    srcs = [\"a.d\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"a.d": "module pkg.demo.a;\nunittest {}\n", "run.d": "void main() {}\n"},
					Want:  files{"demo": "d_library", "demo.srcs": `["a.d"]`, "demo_test": "d_test", "run": "", "tool": "d_binary", "by_hand": "d_test"},
				},
				{
					Write: files{"a.d": "module pkg.demo.a;\n", "run.d": "module pkg.demo.run;\n"},
					Want:  files{"demo": "d_library", "demo.srcs": `["a.d"]`, "demo_test": "", "run": "", "tool": "d_binary", "by_hand": "d_test"},
				},
			},
		},
		{
			name: "a test file of a handwritten test stays out of the library", lang: "d",
			build: "d_test(\n    name = \"by_hand\",\n    srcs = [\"a_test.d\"],\n)\n",
			steps: []fixture.Step{{
				Write: files{"a.d": "module pkg.demo.a;\n", "a_test.d": "module pkg.demo.a_test;\nunittest {}\n"},
				Want:  files{"demo": "d_library", "demo.srcs": `["a.d"]`, "demo_test": "", "by_hand": "d_test"},
			}},
		},
		{
			name: "a generated binary keeps its source without a main and goes with the file", lang: "d",
			steps: []fixture.Step{
				{
					Write: files{"a.d": "module pkg.demo.a;\n", "run.d": "void main() {}\n"},
					Want:  files{"demo.srcs": `["a.d"]`, "run": "d_binary", "run.srcs": `["run.d"]`},
				},
				{Write: files{"run.d": "module pkg.demo.run;\n"}, Want: files{"demo.srcs": `["a.d"]`, "run": "d_binary", "run.srcs": `["run.d"]`}},
				{Remove: []string{"run.d"}, Want: files{"demo.srcs": `["a.d"]`, "run": ""}},
			},
		},
		{
			name: "a test keeps the labels its library also lists", lang: "d",
			build: "d_library(\n    name = \"demo\",\n    srcs = [\"a.d\"],\n    string_srcs = [\"//x:made.txt\"],\n)\n\nd_test(\n    name = \"demo_test\",\n    size = \"small\",\n    srcs = [\"a.d\"],\n    string_srcs = [\"//x:made.txt\", \"//x:more.txt\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.d": "enum t = import(\"made.txt\");\nunittest {}\n"}, Want: files{"demo.string_srcs": `["//x:made.txt"]`, "demo_test.string_srcs": `["//x:made.txt","//x:more.txt"]`}},
			},
		},
		{
			name: "a binary with imports nobody can follow stays", lang: "d",
			build: "d_binary(\n    name = \"main\",\n    srcs = [\"main.d\"],\n    string_srcs = [\"views/a.txt\"],\n)\n\nd_binary(\n    name = \"kept\",\n    srcs = [\"kept.d\"],\n    string_srcs = [\"//x:made.txt\"],  # keep\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"main.d": "enum t = import(name);\nvoid main() {}\n", "kept.d": "enum t = import(name) ~ import(\"gone.txt\");\nvoid main() {}\n", "views/a.txt": ""},
					Want:  files{"main.string_srcs": `["views/a.txt"]`, "kept.string_srcs": `["//x:made.txt"]`},
				},
				{Write: files{"main.d": "enum t = import(\"views/a.txt\");\nvoid main() {}\n"}, Want: files{"main.string_srcs": `["views/a.txt"]`}},
				{Write: files{"new.d": "enum t = import(name);\nvoid main() {}\n"}, Want: files{"new": "d_binary", "main.string_srcs": `["views/a.txt"]`}},
			},
		},
		{
			name: "a crate goes with its root, not with its modules", lang: "rust",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": "mod util;\n", "src/util.rs": "pub fn f() {}\n"}, Want: files{"demo.srcs": `["src/lib.rs","src/util.rs"]`}},
				{Remove: []string{"src/lib.rs"}, Want: files{"demo": ""}},
			},
		},
		{
			name: "a crate with attributes of its own outlives its root", lang: "rust",
			build: "rust_library(\n    name = \"demo\",\n    srcs = [\n        \"src/lib.rs\",\n        \"src/util.rs\",\n    ],\n    crate_name = \"demo\",\n    crate_root = \"src/lib.rs\",\n    rustc_flags = [\"-Cpanic=abort\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": "mod util;\n", "src/util.rs": "pub fn f() {}\n"}, Want: files{"demo": "rust_library"}},
				{Remove: []string{"src/lib.rs"}, Want: files{"demo": "rust_library"}, Notices: uncheckedRust("rust_library", "demo", "the crate root src/lib.rs is missing, or srcs does not list it")},
			},
		},
		{
			name: "a test goes with its file", lang: "zig",
			steps: []fixture.Step{
				{Write: files{"demo.zig": "pub fn f() void {}\n", "demo_test.zig": "test {}\n"}, Want: files{"demo": "zig_library", "demo_test.main": `"demo_test.zig"`}},
				{Remove: []string{"demo_test.zig"}, Want: files{"demo": "zig_library", "demo_test": ""}},
			},
		},
		{
			name: "a test goes with its file", lang: "fortran",
			steps: []fixture.Step{
				{Write: files{"demo.f90": "module demo\nend module demo\n", "demo_test.f90": "program t\nuse demo\nend program t\n"}, Want: files{"demo": "fortran_library", "demo_test.srcs": `["demo_test.f90"]`}},
				{Remove: []string{"demo_test.f90"}, Want: files{"demo": "fortran_library", "demo_test": ""}},
			},
		},
		{
			name: "a changed test outlives its file", lang: "zig",
			build: "zig_test(\n    name = \"demo_test\",\n    size = \"large\",\n    main = \"demo_test.zig\",\n)\n",
			steps: []fixture.Step{{Want: files{"demo_test": "zig_test"}}},
		},
		{
			name: "a binary goes with its files", lang: "go",
			steps: []fixture.Step{
				{Write: files{"main.go": "package main\n\nfunc main() {}\n"}, Want: files{"demo": "go_binary"}},
				{Remove: []string{"main.go"}, Want: files{"demo": ""}},
			},
		},
		{
			name: "a changed binary outlives its files", lang: "go",
			steps: []fixture.Step{
				{Write: files{"main.go": "package main\n\nfunc main() {}\n"}, Want: files{"demo": "go_binary"}},
				{
					Replace: "    name = \"demo\",\n", New: "    name = \"demo\",\n    pure = \"on\",\n",
					Remove: []string{"main.go"}, Want: files{"demo.pure": `"on"`},
					Broken: []string{"go_binary \"demo\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/main.go does not exist; fix or delete the target"},
				},
			},
		},
		{
			name: "a binary with a name of its own outlives its files", lang: "go",
			build: "go_binary(\n    name = \"tool\",\n    srcs = [\"tool.go\"],\n)\n",
			steps: []fixture.Step{{Want: files{"tool": "go_binary"}, Broken: []string{"go_binary \"tool\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/tool.go does not exist; fix or delete the target"}}},
		},
		{
			name: "the app of a directory goes with app.d", lang: "d",
			build: "d_binary(\n    name = \"demo\",\n    srcs = [\"app.d\"],\n)\n",
			steps: []fixture.Step{{Want: files{"demo": ""}}},
		},
		{
			name: "a changed app outlives app.d", lang: "d",
			build: "d_binary(\n    name = \"demo\",\n    srcs = [\"app.d\"],\n    linkopts = [\"-lm\"],\n)\n",
			steps: []fixture.Step{{Want: files{"demo": "d_binary"}, Broken: []string{"d_binary \"demo\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/app.d does not exist; fix or delete the target"}}},
		},
		{
			name: "a library goes with its module, not with its stub", lang: "python",
			steps: []fixture.Step{
				{Write: files{"a.py": "A = 1\n", "a.pyi": "A: int\n"}, Want: files{"a.srcs": `["a.py","a.pyi"]`}},
				{Remove: []string{"a.py"}, Want: files{"a": ""}},
			},
		},
		{
			name: "libraries that someone wrote or changed outlive a module", lang: "python",
			build: "python_library(\n    name = \"stubs\",\n    srcs = [\n        \"a.pyi\",\n        \"gone.py\",\n    ],\n)\n",
			steps: []fixture.Step{
				{Write: files{"a.pyi": "A: int\n", "b.py": "B = 1\n", "b.pyi": "B: int\n"}, Want: files{"stubs": "python_library", "b": "python_library"}},
				{
					Replace: "    name = \"b\",\n", New: "    name = \"b\",\n    tags = [\"mine\"],\n",
					Remove: []string{"b.py"}, Want: files{"stubs": "python_library", "b": "python_library"},
				},
			},
		},
		{
			name: "a plain test goes with its file, one of another name stays", lang: "python", rel: "pkg/tests",
			build: "python_test(\n    name = \"by_hand\",\n    srcs = [\"test_b.py\"],\n    runner = \"plain\",\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"test_a.py": "import unittest\n\n\nclass A(unittest.TestCase):\n    def test_a(self):\n        pass\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n"},
					Want:  files{"test_a.runner": `"plain"`, "by_hand": "python_test"},
				},
				{Remove: []string{"test_a.py"}, Want: files{"test_a": "", "by_hand": "python_test"}},
			},
		},
		{
			name: "an app and a NIF go with their sources, not with their headers", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, [{vsn, \"1.0.0\"}]}.\n", "src/demo.erl": "-module(demo).\n-on_load(init/0).\ninit() -> erlang:load_nif(\"priv/fast\", 0).\n", "include/demo.hrl": "", "c_src/fast.c": "#include \"fast.h\"\n#include <erl_nif.h>\nERL_NIF_INIT(demo, 0, 0, 0, 0, 0)\n", "c_src/fast.h": ""},
					Want:  files{"demo.hdrs": `["include/demo.hrl"]`, "fast.hdrs": `["c_src/fast.h"]`},
				},
				{Remove: []string{"src/demo.erl", "c_src/fast.c"}, Want: files{"demo": "", "fast": ""}},
			},
		},
		{
			name: "a library that turns into a program gives up its name", lang: "go",
			steps: []fixture.Step{
				{Write: files{"go.mod": "module example.test/demo\n", "demo.go": "package demo\n"}, Want: files{"demo": "go_library"}},
				{Write: files{"demo.go": "package main\n\nfunc main() {}\n"}, Want: files{"demo": "go_binary"}},
				{Want: files{"demo": "go_binary"}},
			},
		},
		{
			name: "a test that turns into a program gives up its name", lang: "rust",
			steps: []fixture.Step{
				{Write: files{"src/lib.rs": "pub fn f() {}\n", "tests/api.rs": check, "Cargo.toml": "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"}, Want: files{"api_test": "rust_test"}},
				{Write: files{"src/bin/api_test.rs": "fn main() {}\n"}, Remove: []string{"tests/api.rs"}, Want: files{"api_test": "rust_binary"}},
				{Want: files{"api_test": "rust_binary"}},
			},
		},
		{
			name: "a rule without sources gives up its name", lang: "cc",
			build: "cc_library(\n    name = \"demo_bin\",\n    srcs = [\"old.cc\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"demo.cc": "int main() { return 0; }\n", "lib.cc": "int f() { return 1; }\n"}, Want: files{"demo": "cc_library", "demo_bin": "cc_binary"}},
				{Want: files{"demo": "cc_library", "demo_bin": "cc_binary"}},
			},
		},
		{
			name: "a module goes with its .psm1, not with its scripts", lang: "powershell",
			steps: []fixture.Step{
				{Write: files{"Demo.psm1": ". $PSScriptRoot/Private.ps1\n", "Private.ps1": "function f {}\n"}, Want: files{"demo.srcs": `["Demo.psm1","Private.ps1"]`}},
				{Remove: []string{"Demo.psm1"}, Want: files{"demo": ""}},
			},
		},
		{
			name: "the target of loose scripts is no module", lang: "powershell",
			build: "powershell_source_library(\n    name = \"powershell_files\",\n    srcs = [\n        \"Private.ps1\",\n        \"Settings.psd1\",\n    ],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"Private.ps1": "function f {}\n", "Settings.psd1": "@{}\n"},
					Want:  files{"powershell_files.srcs": `["Private.ps1","Settings.psd1"]`, "demo": ""},
				},
				{
					Write: files{"Demo.psm1": ". $PSScriptRoot/Private.ps1\n"},
					Want:  files{"powershell_files": "powershell_source_library", "demo.srcs": `["Demo.psm1","Private.ps1"]`},
				},
			},
		},
		{
			name: "a package goes with Project.toml and its sources", lang: "julia",
			steps: []fixture.Step{
				{Write: files{"Project.toml": "name = \"Demo\"\n", "src/Demo.jl": "module Demo\nend\n", "test/runtests.jl": "using Demo\n"}, Want: files{"Demo": "julia_library", "Demo_test": "julia_test"}},
				{Write: files{"Project.toml": "[deps]\n"}, Remove: []string{"src/Demo.jl", "test/runtests.jl"}, Want: files{"Demo": "", "Demo_test": ""}},
			},
		},
		{
			name: "changed package rules outlive their sources", lang: "julia",
			build: "julia_library(\n    name = \"Demo\",\n    srcs = [\"src/Demo.jl\"],\n    data = [\n        \"Project.toml\",\n        \"table.csv\",\n    ],\n)\n\njulia_test(\n    name = \"Demo_test\",\n    size = \"large\",\n    srcs = [\"test/runtests.jl\"],\n)\n",
			steps: []fixture.Step{{Write: files{"Project.toml": "[deps]\n"}, Want: files{"Demo": "julia_library", "Demo_test": "julia_test"}}},
		},
		{
			name: "the npm links go with package.json and the lock file", lang: "javascript",
			steps: []fixture.Step{
				{Write: files{"package.json": "{\"name\": \"demo\"}\n", "pnpm-lock.yaml": "lockfileVersion: '9.0'\nimporters:\n  .: {}\n"}, Want: files{"node_modules": "npm_link_all_packages"}},
				{Remove: []string{"pnpm-lock.yaml"}, Want: files{"node_modules": "npm_link_all_packages"}},
				{Remove: []string{"package.json"}, Want: files{"node_modules": ""}},
			},
		},
		{
			name: "a typos config has its own library while it is bound", lang: "ownership", build: "filegroup(name = \"keep\")\n",
			steps: []fixture.Step{
				{Write: configs, Want: sharedLibrary},
				{Replace: "filegroup(name = \"keep\")\n", New: typosConfig, Want: ownLibrary},
				{Want: ownLibrary},
				{Replace: "tool = \"typos\"", New: "tool = \"taplo\"", Want: sharedLibrary},
				{Replace: "tool = \"taplo\"", New: "tool = \"typos\"", Want: ownLibrary},
				{Remove: []string{"words.toml"}, Want: files{"words_file": "", "toml_files.srcs": `["other.toml"]`}},
			},
		},
		{
			name: "a changed library of a typos config stays", lang: "ownership", build: typosConfig,
			steps: []fixture.Step{
				{Write: configs, Want: ownLibrary},
				{Replace: "aspect_hints = [\":words\"],", New: "aspect_hints = [\":words\"],\n    tags = [\"manual\"],", Want: files{"words_file.tags": `["manual"]`, "words_file.srcs": `["words.toml"]`, "toml_files.srcs": `["other.toml"]`}},
			},
		},
		{
			name: "changed npm links outlive package.json", lang: "javascript",
			build: "npm_link_all_packages(\n    name = \"node_modules\",\n    imported_links = [],\n)\n",
			steps: []fixture.Step{{Want: files{"node_modules": "npm_link_all_packages"}}},
		},
	} {
		t.Run(tc.lang+"/"+tc.name, func(t *testing.T) {
			fixture.RerunAt(t, composedByName()[tc.lang], cmp.Or(tc.rel, "pkg/demo"), tc.build, tc.steps...)
		})
	}
}

func TestRuleOfALaterLanguageGivesUpItsName(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "tool")
	fixture.WriteAll(t, dir, map[string]string{"lib.cc": "int f() { return 1; }\n", "tool.cc": "int main() { return 0; }\n"})
	build := "python_library(\n    name = \"tool_bin\",\n    srcs = [\"old.py\"],\n)\n"
	for i, want := range []map[string]string{
		{"tool": "cc_library"},
		{"tool": "cc_library", "tool_bin": "cc_binary"},
		{"tool": "cc_library", "tool_bin": "cc_binary"},
	} {
		file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "tool", []byte(build))
		if err != nil {
			t.Fatal(err)
		}
		args := language.GenerateArgs{
			Config:       &config.Config{RepoRoot: filepath.Dir(dir), RepoName: "demo_repo", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}},
			Dir:          dir,
			Rel:          "tool",
			File:         file,
			RegularFiles: []string{"BUILD.bazel", "lib.cc", "tool.cc"},
		}
		kinds := map[string]rule.KindInfo{}
		common.TakeNamesTaken()
		for _, name := range []string{"cc", "python"} {
			lang := composedByName()[name]()
			result := lang.GenerateRules(args)
			if got := fixture.Refusals(t, lang); len(got) != 0 {
				t.Fatalf("run %d: %s: refusals = %#v, want none", i, name, got)
			}
			maps.Copy(kinds, lang.Kinds())
			args.OtherGen = append(args.OtherGen, result.Gen...)
			args.OtherEmpty = append(args.OtherEmpty, result.Empty...)
		}
		if notices := common.TakeNamesTaken(); (len(notices) == 1) != (i == 0) {
			t.Errorf("run %d: notices = %+v, want one in the first run only", i, notices)
		}
		merger.MergeFile(file, args.OtherEmpty, args.OtherGen, merger.PreResolve, kinds, nil)
		got := map[string]string{}
		for _, r := range file.Rules {
			got[r.Name()] = r.Kind()
		}
		build = string(file.Format())
		if !maps.Equal(got, want) {
			t.Errorf("run %d: rules = %v, want %v in\n%s", i, got, want, build)
		}
	}
}

func TestWebSourcesWithOneStem(t *testing.T) {
	type names = map[string]string
	type step struct {
		files   []string
		want    names
		notices int
	}
	const mine = "javascript_library(\n    name = \"mine\",\n    srcs = [\"b.js\"],\n)\n"
	library := func(kind, name, src string) string {
		return kind + "(\n    name = \"" + name + "\",\n    srcs = [\"" + src + "\"],\n)\n"
	}
	for _, tc := range []struct {
		name, build string
		steps       []step
	}{
		{"a later component leaves the script its label", "", []step{
			{[]string{"+page.js"}, names{"page": "javascript_library"}, 0},
			{[]string{"+page.js", "+page.svelte"}, names{"page": "javascript_library", "page_svelte": "svelte_library"}, 0},
			{[]string{"+page.svelte"}, names{"page_svelte": "svelte_library"}, 0},
		}},
		{"a component and a script", "", []step{
			{[]string{"+page.js", "+page.svelte"}, names{"page": "svelte_library", "page_js": "javascript_library"}, 0},
			{[]string{"+page.js"}, names{"page_js": "javascript_library"}, 0},
		}},
		{"types beside a script", "", []step{
			{[]string{"b.d.ts", "b.js", "c.ts"}, names{"b": "javascript_library", "b_ts": "typescript_library", "c": "typescript_library"}, 0},
		}},
		{"a compiled script gives up its label", library("javascript_library", "b", "b.js"), []step{
			{[]string{"b.js", "b.ts"}, names{"b": "typescript_library"}, 1},
		}},
		{"targets with other names stay", mine + library("javascript_library", "b_js", "b.js"), []step{
			{[]string{"b.js", "b.ts"}, names{"mine": "javascript_library", "b_js": "javascript_library", "b": "typescript_library"}, 1},
		}},
		{"a file changes its language", "", []step{
			{[]string{"b.ts"}, names{"b": "typescript_library"}, 0},
			{[]string{"b.js"}, names{"b": "javascript_library"}, 0},
			{[]string{"b.svelte"}, names{"b": "svelte_library"}, 0},
			{[]string{"b.js"}, names{"b": "javascript_library"}, 0},
			{[]string{"b.ts"}, names{"b": "typescript_library"}, 0},
			{[]string{"b.svelte"}, names{"b": "svelte_library"}, 0},
		}},
		{"two files of one language", "", []step{
			{[]string{"b.mjs"}, names{"b": "javascript_library"}, 0},
			{[]string{"b.js", "b.mjs"}, names{"b": "javascript_library", "b_js": "javascript_library"}, 0},
		}},
		{"two files that compile to one", "", []step{
			{[]string{"b.ts", "b.tsx"}, names{"b": "typescript_library"}, 1},
		}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			build := tc.build
			for i, step := range tc.steps {
				dir := filepath.Join(t.TempDir(), "web")
				content := map[string]string{}
				for _, name := range step.files {
					content[name] = "export {};\n"
					if strings.HasSuffix(name, ".svelte") {
						content[name] = "<p>hi</p>\n"
					}
				}
				fixture.WriteAll(t, dir, content)
				fixture.Write(t, filepath.Dir(dir), "tsconfig.json", "{}\n")
				for _, count := range []string{"first", "second"} {
					file, err := rule.LoadData(filepath.Join(dir, "BUILD.bazel"), "web", []byte(build))
					if err != nil {
						t.Fatal(err)
					}
					args := language.GenerateArgs{
						Config:       &config.Config{RepoRoot: filepath.Dir(dir), RepoName: "demo_repo", ValidBuildFileNames: config.DefaultValidBuildFileNames, Exts: map[string]any{}},
						Dir:          dir,
						Rel:          "web",
						File:         file,
						RegularFiles: append([]string{"BUILD.bazel"}, step.files...),
					}
					kinds := map[string]rule.KindInfo{}
					common.TakeNamesTaken()
					for _, name := range []string{"javascript", "svelte", "typescript"} {
						lang := composedByName()[name]()
						result := lang.GenerateRules(args)
						if got := fixture.Refusals(t, lang); len(got) != 0 {
							t.Fatalf("step %d: %s: refusals = %#v, want none", i, name, got)
						}
						maps.Copy(kinds, lang.Kinds())
						args.OtherGen = append(args.OtherGen, result.Gen...)
						args.OtherEmpty = append(args.OtherEmpty, result.Empty...)
					}
					if notices := common.TakeNamesTaken(); len(notices) != step.notices {
						t.Errorf("step %d: notices = %+v, want %d", i, notices, step.notices)
					}
					merger.MergeFile(file, args.OtherEmpty, args.OtherGen, merger.PreResolve, kinds, nil)
					got := names{}
					for _, r := range file.Rules {
						got[r.Name()] = r.Kind()
					}
					before := build
					build = string(file.Format())
					if !maps.Equal(got, step.want) {
						t.Errorf("step %d, %s run: rules = %v, want %v in\n%s", i, count, got, step.want, build)
					}
					if count == "second" && build != before {
						t.Errorf("step %d: second run changed\n%s\nto\n%s", i, before, build)
					}
				}
			}
		})
	}
}

func TestExcludeOutlivesTheOnlyLoad(t *testing.T) {
	const exclude = "# gazelle:exclude skipped.py\n"
	root := t.TempDir()
	fixture.WriteAll(t, root, map[string]string{
		"BUILD.bazel": exclude + "load(\"@rules_dx//python:defs.bzl\", \"python_library\")\n\npython_library(\n    name = \"gone\",\n    srcs = [\"gone.py\"],\n)\n",
		"skipped.py":  "A = 1\n",
	})
	for _, count := range []string{"first", "second"} {
		lang := composedByName()["python"]()
		lifecycle(t, lang).Before(context.Background())
		cexts := []config.Configurer{&walk.Configurer{}, lang}
		cfg := freshConfig(root)
		flags := flag.NewFlagSet("gazelle", flag.ContinueOnError)
		for _, cext := range cexts {
			cext.RegisterFlags(flags, "update", cfg)
		}
		if err := flags.Parse(nil); err != nil {
			t.Fatal(err)
		}
		for _, cext := range cexts {
			if err := cext.CheckFlags(flags, cfg); err != nil {
				t.Fatal(err)
			}
		}
		err := walk.Walk2(cfg, cexts, []string{root}, walk.VisitAllUpdateSubdirsMode, func(args walk.Walk2FuncArgs) walk.Walk2FuncResult {
			result := lang.GenerateRules(language.GenerateArgs{Config: args.Config, Dir: args.Dir, Rel: args.Rel, File: args.File, RegularFiles: args.RegularFiles})
			merger.MergeFile(args.File, result.Empty, result.Gen, merger.PreResolve, lang.Kinds(), nil)
			merger.FixLoads(args.File, unionApparentLoads(func(string) string { return "" }))
			return walk.Walk2FuncResult{Err: args.File.Save(args.File.Path)}
		})
		if err != nil {
			t.Fatal(err)
		}
		if got := fixture.Refusals(t, lang); len(got) != 0 {
			t.Fatalf("%s run: refusals = %#v, want none", count, got)
		}
		got, err := os.ReadFile(filepath.Join(root, "BUILD.bazel"))
		if err != nil {
			t.Fatal(err)
		}
		if string(got) != exclude {
			t.Errorf("%s run left\n%s\nwant\n%s", count, got, exclude)
		}
	}
}

func TestDeletedSources(t *testing.T) {
	for _, tc := range []struct{ lang, name, kind, attrs, changed string }{
		{"cc", "gone_test", "cc_test", `srcs = ["gone_test.cc"], size = "small"`, `srcs = ["gone_test.cc"], size = "large"`},
		{"cc", "gone_test", "cc_test", `srcs = ["gone_test.cc"]`, `srcs = ["gone_test.cc"], tags = ["manual"]`},
		{"cc", "demo", "cc_library", `srcs = ["gone.cc"]`, `srcs = ["gone.cc", "//x:other.c"]`},
		{"cc", "demo", "cc_library", `hdrs = ["gone.h"]`, `hdrs = ["gone.h"], defines = ["X"]`},
		{"cc", "demo", "cc_library", `srcs = ["gone.cc"], testonly = True`, `srcs = ["gone.cc"], testonly = False`},
		{"cc", "demo", "cc_library", `srcs = ["gone.cc"], target_compatible_with = ["@platforms//os:android"]`, `srcs = ["gone.cc"], target_compatible_with = ["@platforms//os:linux"]`},
		{"cc", "demo_cuda", "cuda_library", `srcs = ["gone.cu"], gpu_archs = ["sm_89"]`, `srcs = ["gone.cu"], gpu_archs = ["sm_120"]`},
		{"java", "gone_test", "java_test", `srcs = ["GoneTest.java"], test_class = "demo.GoneTest"`, `srcs = ["GoneTest.java"], test_class = "demo.AllTests"`},
		{"java", "demo", "java_library", `srcs = ["Gone.java"], platforms = ["android"]`, `srcs = ["Gone.java"], platforms = ["jvm"]`},
		{"haskell", "Gone", "haskell_binary", `srcs = ["Gone.hs"], main_function = "Gone.main"`, `srcs = ["Gone.hs"], main_function = "Gone.run"`},
		{"swift", "demo", "swift_library", `srcs = ["Gone.swift"], module_name = "demo"`, `srcs = ["Gone.swift"], module_name = "Other"`},
		{"typescript", "gone", "typescript_library", `srcs = ["gone.ts"]`, `srcs = ["gone.ts"], declaration = False`},
		{"typescript", "gone", "typescript_library", `srcs = ["gone.ts"], tsconfig = "//:tsconfig"`, `srcs = ["gone.ts"], declaration = True`},
		{"typescript", "gone", "typescript_library", `declaration_srcs = ["gone.d.ts"]`, `declaration_srcs = ["gone.d.ts"], tags = ["manual"]`},
		{"javascript", "gone_test", "javascript_test", `srcs = ["gone.test.js"], node_modules = "//:node_modules", package_json = "//:package_json"`, `srcs = ["gone.test.js"], node_modules = "//web:node_modules", package_json = "//:package_json"`},
		{"ocaml", "gone", "ocaml_module", `src = "gone.ml", sig = "gone.mli"`, `src = "gone.ml", opts = ["-w"]`},
		{"ocaml", "gone_test", "ocaml_test", `main = "gone_test.ml", size = "small"`, `main = "gone_test.ml", size = "large"`},
		{"ocaml", "gone_test", "ocaml_test", `main = "gone_test.ml"`, `main = "gone_test.ml", tags = ["manual"]`},
		{"python", "gone", "python_library", `srcs = ["gone.py"], imports = [".."]`, `srcs = ["gone.py"], imports = [".."], tags = ["manual"]`},
		{"julia", "gone_test", "julia_test", `srcs = ["test/gone_test.jl"], size = "small"`, `srcs = ["test/gone_test.jl"], size = "large"`},
		{"julia", "gone_test", "julia_test", `srcs = ["test/gone_test.jl"]`, `srcs = ["test/gone_test.jl"], tags = ["manual"]`},
		{"python", "ruff_config", "dx_tool_config", `src = "ruff.toml", tool = "ruff", visibility = ["//pkg/demo:__subpackages__"]`, `src = "ruff.toml", tool = "ruff", visibility = ["//other:__pkg__"]`},
		{"protobuf", "demo_proto", "protobuf_library", `srcs = ["gone.proto"], option_deps = ["//options:options_proto"]`, `srcs = ["gone.proto"], option_deps = ["//options:options_proto"], tags = ["manual"]`},
		{"cc", "demo", "cc_library", `srcs = ["gone.cc"], alwayslink = True, target_compatible_with = ["@platforms//os:android"]`, `srcs = ["gone.cc"], alwayslink = True`},
		{"rust", "demo_build_script", "rust_build_script", `srcs = ["build.rs"], crate_features = [], crate_name = "demo_build_script", crate_root = "build.rs", edition = "2021", emit_warnings = True, pkg_name = "demo", use_cc_toolchain = 1, use_default_shell_env = 0, version = "0.1.0"`, `srcs = ["build.rs"], crate_features = ["x"], crate_name = "demo_build_script", crate_root = "build.rs", edition = "2021", pkg_name = "demo"`},
		{"rust", "plain", "rust_test", `srcs = ["tests/plain.rs"], crate_root = "tests/plain.rs", edition = "2021", size = "small", use_libtest_harness = False`, `srcs = ["tests/plain.rs"], crate_root = "tests/plain.rs", rustc_flags = ["-g"], use_libtest_harness = False`},
		{"rust", "demo_build_script", "rust_build_script", `srcs = ["build.rs"], edition = "2021", pkg_name = "demo", use_cc_toolchain = 1, use_default_shell_env = 0, version = "0.1.0"`, `srcs = ["build.rs"], edition = "2021", emit_warnings = False, pkg_name = "demo"`},
		{"rust", "plain", "rust_test", `srcs = ["tests/plain.rs"], edition = "2021", use_libtest_harness = False`, `srcs = ["tests/plain.rs"], rustc_flags = ["-g"], use_libtest_harness = False`},
		{"elixir", "demo", "elixir_app", `srcs = ["lib/gone.ex"], app_version = "1"`, `srcs = ["lib/gone.ex"], priv = ["a.txt"]`},
	} {
		var broken []string
		if tc.kind == "haskell_binary" {
			broken = []string{"haskell_binary \"Gone\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/Gone.hs does not exist; fix or delete the target"}
		}
		for _, state := range []struct {
			attrs, want string
			broken      []string
		}{{attrs: tc.attrs}, {tc.changed, tc.kind, broken}} {
			t.Run(tc.lang+"/"+state.attrs, func(t *testing.T) {
				build := tc.kind + "(name = \"" + tc.name + "\", " + state.attrs + ")\n"
				fixture.Rerun(t, composedByName()[tc.lang], build, fixture.Step{Want: map[string]string{tc.name: state.want}, Broken: state.broken})
			})
		}
	}
}

func TestRulesThatGazelleCouldNotWriteStay(t *testing.T) {
	julia := map[string]string{"Project.toml": "[deps]\n"}
	broken := map[string][]string{
		"go/another name": {"go_binary \"mine\" in pkg/demo/BUILD.bazel is broken: main file pkg/demo/gone.go does not exist; fix or delete the target"},
		"d/another name":  {"d_binary \"mine\" in pkg/demo/BUILD.bazel is broken: main files pkg/demo/app.d, pkg/demo/gone.d do not exist; fix or delete the target"},
	}
	for _, tc := range []struct {
		lang, name, rule string
		present          map[string]string
	}{
		{"julia", "another name", `julia_library(name = "mine", srcs = ["src/gone.jl"])`, julia},
		{"julia", "another source", `julia_library(name = "gone", srcs = ["src/gone.jl", "tools/helper.jl"])`, julia},
		{"julia", "another name and source", `julia_library(name = "mine", srcs = ["src/gone.jl", "tools/helper.jl"])`, julia},
		{"julia", "a test of another file", `julia_test(name = "mine_test", srcs = ["test/gone.jl"])`, julia},
		{"erlang", "another name", `erlang_nif(name = "mine", srcs = ["c_src/gone.c"], hdrs = ["c_src/gone.h"])`, nil},
		{"erlang", "another name and source", `erlang_nif(name = "mine", srcs = ["c_src/gone.c", "native/extra.c"])`, nil},
		{"erlang", "another source of an app", `erlang_app(name = "demo", srcs = ["src/gone.erl", "gen/extra.erl"])`, nil},
		{"powershell", "another name", `powershell_library(name = "mine", srcs = ["Gone.psm1", "util.ps1"])`, nil},
		{"powershell", "another source", `powershell_library(name = "demo", srcs = ["Gone.psm1", "lib/util.ps1"])`, nil},
		{"python", "another name", `python_library(name = "mine", srcs = ["gone.py", "util.pyi"])`, nil},
		{"python", "another source", `python_library(name = "gone", srcs = ["gone.py", "util.pyi"])`, nil},
		{"go", "another name", `go_binary(name = "mine", srcs = ["gone.go"])`, nil},
		{"go", "another source", `go_binary(name = "demo", srcs = ["gone.go", "util.c"])`, nil},
		{"d", "another name", `d_binary(name = "mine", srcs = ["app.d", "gone.d"])`, nil},
		{"d", "another source", `d_binary(name = "demo", srcs = ["app.d", "util.c"])`, nil},
	} {
		t.Run(tc.lang+"/"+tc.name, func(t *testing.T) {
			kind, rest, _ := strings.Cut(tc.rule, "(")
			name, _, _ := strings.Cut(strings.TrimPrefix(rest, `name = "`), `"`)
			present := map[string]string{"tools/helper.jl": "", "native/extra.c": "", "c_src/gone.h": "", "gen/extra.erl": "", "util.ps1": "", "lib/util.ps1": "", "util.pyi": "", "util.c": ""}
			for file := range present {
				if !strings.Contains(tc.rule, `"`+file+`"`) {
					delete(present, file)
				}
			}
			maps.Copy(present, tc.present)
			fixture.Rerun(t, composedByName()[tc.lang], tc.rule+"\n", fixture.Step{Write: present, Want: map[string]string{name: kind}, Broken: broken[tc.lang+"/"+tc.name]})
		})
	}
}
