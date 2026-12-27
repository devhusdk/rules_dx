package protobuf

import (
	"reflect"
	"testing"
)

func TestParseImports(t *testing.T) {
	src := `syntax = "proto3";
package demo;

import "pkg/x.proto";
import public "google/protobuf/timestamp.proto";
import weak 'other/y.proto';
// import "commented/out.proto";
/* import "block/out.proto"; */
import "pkg/x.proto";
message M { string s = 1; }
`
	want := []string{"google/protobuf/timestamp.proto", "other/y.proto", "pkg/x.proto"}
	if got := Parse([]byte(src)).Imports; !reflect.DeepEqual(got, want) {
		t.Errorf("Imports = %v, want %v", got, want)
	}
}

func TestParse(t *testing.T) {
	for _, tc := range []struct {
		name, src string
		want      File
	}{
		{
			"one line",
			`syntax="proto3";package a.b;option go_package="x.dev/a;a";import"x.proto";import "y.proto";service S{}`,
			File{Imports: []string{"x.proto", "y.proto"}, HasService: true, GoImportPath: "x.dev/a", JavaPackage: "a.b", CSharpNamespace: "A.B", Java: JavaNames{Declared: []string{"S"}, Services: []string{"S"}}},
		},
		{
			"option import",
			"edition = \"2024\";\nimport option \"options.proto\";\nimport \"x.proto\";\n",
			File{Imports: []string{"x.proto"}, OptionImports: []string{"options.proto"}, HasEdition: true, Java: JavaNames{OnePerFile: true}},
		},
		{
			"comment markers in strings",
			"option java_package = \"dev.x\";\noption (doc) = \"https://x.dev/*\";\noption go_package = \"x.dev//a\";\nservice S {}\n/* end */\n",
			File{HasService: true, GoImportPath: "x.dev//a", JavaPackage: "dev.x", Java: JavaNames{Declared: []string{"S"}, Services: []string{"S"}}},
		},
		{
			"statements in strings",
			"option (doc) = \"; import 'x.proto'; service S {\";\n",
			File{},
		},
	} {
		if got := Parse([]byte(tc.src)); !reflect.DeepEqual(got, tc.want) {
			t.Errorf("%s: got %+v, want %+v", tc.name, got, tc.want)
		}
	}
}

func TestHasService(t *testing.T) {
	cases := map[string]bool{
		"service Greeter {\n  rpc Hi(A) returns (B);\n}": true,
		"  service Greeter{}":                            true,
		"// service Greeter {}":                          false,
		"/* service Greeter {} */":                       false,
		"message Service { string service = 1; }":        false,
	}
	for in, want := range cases {
		if got := Parse([]byte(in)).HasService; got != want {
			t.Errorf("HasService(%q) = %v, want %v", in, got, want)
		}
	}
}
