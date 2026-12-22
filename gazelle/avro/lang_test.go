package avro

import (
	"reflect"
	"testing"
)

func TestParseImports(t *testing.T) {
	got := ParseImports([]byte("protocol P { import idl \"d.avdl\";\n  import idl \"b.avdl\"; import schema \"e.avsc\";\n  @doc(\"/* import idl \")   import schema \"a/c.avsc\";\n  import protocol \"skip.avpr\";\n  // import idl \"skipped.avdl\";\n  /**/\n}\n"))
	want := []string{"a/c.avsc", "b.avdl", "d.avdl", "e.avsc"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ParseImports = %v, want %v", got, want)
	}
}
