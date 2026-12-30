package zig

import (
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
	"github.com/devhusdk/rules_dx/gazelle/common/fixture"

	"github.com/bazelbuild/buildtools/build"
)

func TestBuildOptionsFromBuildScript(t *testing.T) {
	const module = `pub fn build(b: *std.Build) void {
    const demo = b.addModule("demo", .{ .root_source_file = b.path("src/demo.zig") });
`
	tests := []struct {
		name   string
		script string
		want   map[string][]string
	}{
		{
			name: "literals",
			script: `const options = b.addOptions();
    options.addOption(bool, "debug", false);
    options.addOption([]const u8, "greeting", "a\"b");
    options.addOption(?u32, "limit", null);
    options.addOption(i8, "low", -1);
    demo.addOptions("build", options);`,
			want: map[string][]string{"build": {"debug: bool = false", `greeting: []const u8 = "a\"b"`, "limit: ?u32 = null", "low: i8 = -1"}},
		},
		{
			name: "command line defaults",
			script: `const blocking = b.option(bool, "blocking", "Block") orelse true;
    const options = b.addOptions();
    demo.addOptions("build", options);
    options.addOption(bool, "blocking", blocking);
    options.addOption(?[]const u8, "name", b.option([]const u8, "name", "Name"));`,
			want: map[string][]string{"build": {"blocking: bool = true", "name: ?[]const u8 = null"}},
		},
		{
			name: "computed values and own types are left out",
			script: `const options = b.addOptions();
    options.addOption(bool, "kept", true);
    options.addOption(bool, "computed", target.result.os.tag == .windows);
    options.addOption(Mode, "mode", .fast);
    demo.addOptions("build", options);`,
			want: map[string][]string{"build": {"kept: bool = true"}},
		},
		{
			name: "another module and a test do not change it",
			script: `{
        const options = b.addOptions();
        options.addOption(bool, "blocking", false);
        demo.addOptions("build", options);
    }
    const tests = b.addTest(.{ .root_module = demo });
    const options = b.addOptions();
    options.addOption(bool, "blocking", true);
    tests.root_module.addOptions("build", options);
    const other = b.dependency("other", .{}).module("other");
    other.addOptions("build", options);`,
			want: map[string][]string{"build": {"blocking: bool = false"}},
		},
		{
			name:   "none",
			script: `const options = b.addOptions();`,
		},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			args := fixture.Args(t, "demo/src", map[string]string{
				"demo/build.zig":    module + test.script + "\n}\n",
				"demo/src/demo.zig": "const build = @import(\"build\");\n",
			}, []string{"demo.zig"})
			result := NewLanguage().GenerateRules(args)
			var got map[string][]string
			if attr := result.Gen[0].Attr("build_options"); attr != nil {
				got = writtenOptions(t, attr)
			}
			if !reflect.DeepEqual(got, test.want) {
				t.Errorf("build_options = %v, want %v", got, test.want)
			}
			names, _ := common.UnwrapImportSet(result.Imports[0])
			if imported := len(names) == 1; imported != (test.want == nil) {
				t.Errorf("imports = %q", names)
			}
		})
	}
}

func writtenOptions(t *testing.T, attr build.Expr) map[string][]string {
	t.Helper()
	dict, ok := attr.(*build.DictExpr)
	if !ok {
		t.Fatalf("build_options is %T, want a dict", attr)
	}
	options := make(map[string][]string, len(dict.List))
	for _, entry := range dict.List {
		key, isString := entry.Key.(*build.StringExpr)
		list, isList := entry.Value.(*build.ListExpr)
		if !isString || !isList {
			t.Fatalf("build_options entry is %T: %T", entry.Key, entry.Value)
		}
		values := []string{}
		for _, value := range list.List {
			text, isText := value.(*build.StringExpr)
			if !isText {
				t.Fatalf("declaration is %T, want a string", value)
			}
			values = append(values, text.Value)
		}
		options[key.Value] = values
	}
	return options
}
