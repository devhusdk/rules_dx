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
