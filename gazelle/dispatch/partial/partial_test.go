package partial

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestOnlyAnErrorWithoutAPackageStaysFatal(t *testing.T) {
	path := filepath.Join(t.TempDir(), "report.json")
	t.Setenv(envReport, path)
	lost := common.GenerationError{Language: "go", Message: "go: no package"}
	got := recordRun([]string{"", "a"}, []common.GenerationError{
		{Package: common.InPackage("a"), Kind: common.KindUnresolvedImport, Message: "unresolved"},
		{Package: common.InPackage("a"), Kind: common.KindAmbiguousImport, Message: "ambiguous"},
		{Package: common.InPackage("b"), Message: "own"},
		{Package: common.InPackage("c"), Generating: common.InPackage(""), Message: "found from the root"},
		lost,
	})
	if want := []common.GenerationError{lost}; !reflect.DeepEqual(got, want) {
		t.Errorf("fatal = %+v, want %+v", got, want)
	}
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	want := `{"updated":["","a"],"failures":[{"package":"b","error":"//b: own"},{"package":"","error":"//c: found from the root"}]}`
	if string(data) != want {
		t.Errorf("report = %s, want %s", data, want)
	}
}

func TestAReportThatCannotBeWrittenIsFatal(t *testing.T) {
	for _, path := range []string{"", filepath.Join(t.TempDir(), "missing", "report.json")} {
		t.Setenv(envReport, path)
		if got := recordRun(nil, nil); len(got) != 1 || got[0].Package.Known {
			t.Errorf("%q: fatal = %+v, want one error without a package", path, got)
		}
	}
}
