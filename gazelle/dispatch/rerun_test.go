package dispatch

import (
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common/fixture"
)

func TestRunsAgainAfterFilesChange(t *testing.T) {
	type files = map[string]string
	const (
		checks   = "#[cfg(test)]\nmod checks;\n"
		reads    = "const A: &str = include_str!(\"../a.txt\");\n"
		check    = "#[test]\nfn t() {}\n"
		selected = "select({\"//os:windows\":[\"//x:win.txt\"],\"//conditions:default\":[]})"
		shTest   = "sh_test(\n    name = \"smoke\",\n    srcs = [\"smoke.sh\"],\n)\n"
		library  = "rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    compile_data = [\"a.txt\"] + select({\n        \"//os:windows\": [\"//x:win.txt\"],\n        \"//conditions:default\": [],\n    }),\n    crate_name = \"demo\",\n    crate_root = \"src/lib.rs\",\n)\n"
	)
	variants := "rust_library(\n    name = \"demo_slow\",\n    srcs = [\"src/lib.rs\"],\n    compile_data = [\"a.txt\"],\n    crate_features = [\"slow\"],\n    crate_root = \"src/lib.rs\",\n)\n\n" +
		"rust_library(\n    name = \"demo\",\n    srcs = [\"src/lib.rs\"],\n    crate_root = \"src/lib.rs\",\n)\n\n" +
		"rust_test(\n    name = \"demo_test\",\n    crate = \":demo\",\n)\n\n" +
		"rust_test(\n    name = \"demo_slow_test\",\n    compile_data = [\"a.txt\"],\n    crate = \":demo\",\n    crate_features = [\"slow\"],\n)\n\n" +
		"rust_test(\n    name = \"api_test\",\n    srcs = [\"tests/api.rs\"],\n    crate_root = \"tests/api.rs\",\n)\n\n" +
		"rust_test(\n    name = \"api_slow_test\",\n    srcs = [\"tests/api.rs\"],\n    compile_data = [\"a.txt\"],\n    crate_features = [\"slow\"],\n    crate_root = \"tests/api.rs\",\n)\n"
	for _, tc := range []struct {
		name, lang, build string
		steps             []fixture.Step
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
				{Remove: []string{"tests/api.rs"}, Want: files{"demo_slow": "rust_library", "demo_slow_test": "rust_test", "api_slow_test": "", "api_test": ""}},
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
			name: "tests go with their sources, then the app with its .app.src", lang: "erlang",
			steps: []fixture.Step{
				{
					Write: files{"src/demo.app.src": "{application, demo, []}.\n", "src/demo.erl": "-module(demo).\n", "test/demo_tests.erl": "-module(demo_tests).\n"},
					Want:  files{"erlang_app": "erlang_app", "demo_test": "erlang_eunit_test", "test_modules": "erlang_bytecode", "test_erlang_app": "erlang_test_app", "test_erlc_opts": "erlang_erlc_opts"},
				},
				{
					Remove: []string{"test/demo_tests.erl"},
					Want:   files{"erlang_app": "erlang_app", "demo_test": "", "test_modules": "", "test_erlang_app": "", "test_erlc_opts": ""},
				},
				{Write: files{"test/demo_tests.erl": "-module(demo_tests).\n"}, Want: files{"demo_test": "erlang_eunit_test"}},
				{Remove: []string{"src/demo.app.src"}, Want: files{"erlang_app": "erlang_app", "demo_test": "erlang_eunit_test"}},
				{
					Remove: []string{"src/demo.erl", "test/demo_tests.erl"},
					Want:   files{"erlang_app": "", "demo_test": "", "test_modules": "", "test_erlang_app": "", "test_erlc_opts": ""},
				},
			},
		},
		{
			name: "only the app without sources goes", lang: "erlang",
			build: "erlang_app(\n    name = \"a\",\n    srcs = [\"src/a.erl\"],\n    app_name = \"a\",\n)\n\nerlang_app(\n    name = \"b\",\n    srcs = [\"src/b.erl\"],\n    app_name = \"b\",\n)\n",
			steps: []fixture.Step{{Write: files{"src/b.erl": "-module(b).\n"}, Want: files{"a": "", "b": "erlang_app"}}},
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
				{Remove: []string{"pubspec.yaml"}, Want: files{"demo": "dart_library", "pubspec-metadata": "dart_package_metadata"}},
				{Remove: []string{"lib/demo.dart"}, Want: files{"demo": "", "pubspec-metadata": ""}},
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
			name: "an app of a library in another language stays", lang: "swift",
			build: "objc_library(\n    name = \"demo\",\n    srcs = [\"main.m\"],\n)\n\napple_ios_app(\n    name = \"demo_app\",\n    entry = \":demo\",\n)\n",
			steps: []fixture.Step{{Write: files{"main.m": ""}, Want: files{"demo_app": "apple_ios_app"}}},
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
			name: "the config goes with tsconfig.json", lang: "typescript",
			steps: []fixture.Step{
				{Write: files{"../../tsconfig.json": "{}\n", "tsconfig.json": "{}\n", "a.ts": "export const a = 1;\n"}, Want: files{"tsconfig": "typescript_config", "a.tsconfig": "\":tsconfig\""}},
				{Remove: []string{"tsconfig.json"}, Want: files{"tsconfig": "", "a.tsconfig": "\"//:tsconfig\""}},
			},
		},
		{
			name: "a config of another file stays", lang: "typescript",
			build: "typescript_config(\n    name = \"tsconfig\",\n    src = \"tsconfig.app.json\",\n)\n",
			steps: []fixture.Step{
				{Write: files{"tsconfig.app.json": "{}\n", "tsconfig.json": "{}\n"}, Want: files{"tsconfig.src": "\"tsconfig.app.json\""}},
				{Remove: []string{"tsconfig.json"}, Want: files{"tsconfig.src": "\"tsconfig.app.json\""}},
				{Remove: []string{"tsconfig.app.json"}, Want: files{"tsconfig": ""}},
			},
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
			name: "bindings follow the options and services of a schema", lang: "protobuf",
			steps: []fixture.Step{
				{
					Write: files{
						"../../MODULE.bazel": "bazel_dep(name = \"rules_go\")\nbazel_dep(name = \"rules_java\")\nbazel_dep(name = \"grpc-java\")\n",
						"user.proto":         "syntax = \"proto3\";\npackage user;\noption go_package = \"example.com/user\";\nservice Users {}\n",
					},
					Want: files{"demo_proto": "proto_library", "demo_go_proto.compilers": `["@rules_go//proto:go_proto","@rules_go//proto:go_grpc_v2"]`, "demo_java_proto": "java_proto_library", "demo_java_grpc": "java_grpc_library"},
				},
				{
					Write: files{"user.proto": "syntax = \"proto3\";\npackage user;\noption go_package = \"example.com/user\";\n"},
					Want:  files{"demo_go_proto": "go_proto_library", "demo_go_proto.compilers": "", "demo_java_proto": "java_proto_library", "demo_java_grpc": ""},
				},
				{
					Write: files{"user.proto": "syntax = \"proto3\";\npackage user;\n"},
					Want:  files{"demo_proto": "proto_library", "demo_go_proto": "", "demo_java_proto": "java_proto_library"},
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
				{Replace: `main = "//x:made.js"`, New: `main = "cli.js"`, Remove: []string{"cli.js"}, Want: files{"main_bin.main": `"main.js"`, "main_bin.data": `[":main"]`}},
			},
		},
		{
			name: "a binary keeps an entry point of its own", lang: "python",
			build: "python_binary(\n    name = \"main_bin\",\n    main = \"cli.py\",\n    deps = [\":cli\", \":main\"],\n)\n",
			steps: []fixture.Step{
				{Write: files{"main.py": "", "cli.py": ""}, Want: files{"main_bin.main": `"cli.py"`, "main_bin.deps": `[":cli",":main"]`}},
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
				{Remove: []string{"cli.ts"}, Want: files{"main_bin.srcs": `["main.ts"]`, "main_bin.main": `"main.ts"`}},
			},
		},
		{
			name: "a Rust binding goes when the library has two schemas", lang: "flatbuffers",
			steps: []fixture.Step{
				{
					Write: files{"../../MODULE.bazel": "bazel_dep(name = \"rules_cc\")\nbazel_dep(name = \"rules_rust\")\n", "a.fbs": "table A {}\n"},
					Want:  files{"demo": "flatbuffers_library", "demo_cc": "flatbuffers_cc_library", "demo_rust": "flatbuffers_rust_library"},
				},
				{Write: files{"b.fbs": "table B {}\n"}, Want: files{"demo.srcs": `["a.fbs","b.fbs"]`, "demo_cc": "flatbuffers_cc_library", "demo_rust": ""}},
				{Remove: []string{"a.fbs"}, Want: files{"demo.srcs": `["b.fbs"]`, "demo_rust": "flatbuffers_rust_library"}},
				{Remove: []string{"b.fbs"}, Want: files{"demo": "", "demo_cc": "", "demo_rust": ""}},
			},
		},
		{
			name: "an embedded file is renamed beside a shell test", lang: "go", build: shTest,
			steps: []fixture.Step{
				{Write: files{"demo.go": "package demo\n\nimport _ \"embed\"\n\n//go:embed a.txt\nvar a string\n", "a.txt": ""}, Want: files{"demo.embedsrcs": `["a.txt"]`}},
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
			name: "a test goes with the last unittest, a binary with its main", lang: "d",
			build: "d_binary(\n    name = \"tool\",\n    srcs = [\"run.d\"],\n)\n\nd_test(\n    name = \"by_hand\",\n    srcs = [\"a.d\"],\n)\n",
			steps: []fixture.Step{
				{
					Write: files{"a.d": "module pkg.demo.a;\nunittest {}\n", "run.d": "void main() {}\n"},
					Want:  files{"demo": "d_library", "demo_test": "d_test", "run": "d_binary", "tool": "d_binary", "by_hand": "d_test"},
				},
				{
					Write: files{"a.d": "module pkg.demo.a;\n", "run.d": "module pkg.demo.run;\n"},
					Want:  files{"demo": "d_library", "demo_test": "", "run": "", "tool": "d_binary", "by_hand": "d_test"},
				},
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
	} {
		t.Run(tc.lang+"/"+tc.name, func(t *testing.T) {
			fixture.Rerun(t, composedByName()[tc.lang], tc.build, tc.steps...)
		})
	}
}
