package thrift

import (
	"reflect"
	"testing"
)

func TestParseImports(t *testing.T) {
	got := ParseImports([]byte("include \"b.thrift\"\n// include \"skipped.thrift\"\n# include \"hash.thrift\"\ninclude 'a/c.thrift' include \"d.thrift\"\ncpp_include \"skipped.h\"\nconst string C = \"/* # include \"\ninclude \"e.thrift\"\n/**/\nstruct S {}\n"))
	want := []string{"a/c.thrift", "b.thrift", "d.thrift", "e.thrift"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}
