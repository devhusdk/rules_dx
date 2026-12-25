package dispatch

import (
	"encoding/json"
	"os"
	"strings"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/rule"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

func TestOmittedDefaultsAreWhatTheMacrosSet(t *testing.T) {
	content, err := os.ReadFile("tests/default_attrs.json")
	if err != nil {
		t.Fatal(err)
	}
	var defaults map[string]map[string]any
	if err = json.Unmarshal(content, &defaults); err != nil {
		t.Fatal(err)
	}
	for kind, attrs := range defaults {
		for attr, value := range attrs {
			if value == nil {
				t.Errorf("%s declares other targets without %s", kind, attr)
				continue
			}
			r := rule.NewRule(kind, "demo")
			r.SetAttr(attr, value)
			if !common.OmittedDefault(r, attr) {
				t.Errorf("%s sets %s = %v, which generate does not leave out", kind, attr, value)
			}
		}
	}
	for _, lang := range composedLanguages() {
		for kind := range lang.Kinds() {
			if (strings.HasSuffix(kind, "_test") || strings.HasSuffix(kind, "_bench")) && defaults[kind] == nil {
				t.Errorf("tests/BUILD.bazel declares no %s", kind)
			}
		}
	}
}
