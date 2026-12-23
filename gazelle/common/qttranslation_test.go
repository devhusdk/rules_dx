package common

import (
	"slices"
	"testing"

	"github.com/bazelbuild/bazel-gazelle/language"
	"github.com/devhusdk/rules_dx/gazelle/common/treetest"
)

func TestWithoutQtTranslations(t *testing.T) {
	const xml = "<?xml version=\"1.0\"?>\n<!DOCTYPE TS>\n<TS></TS>\n"
	for _, tc := range []struct {
		name  string
		files map[string]string
		want  []string
		fails bool
	}{
		{"xml declaration", map[string]string{"de.ts": xml}, nil, false},
		{"doctype", map[string]string{"de.ts": "<!DOCTYPE TS><TS></TS>"}, nil, false},
		{"byte order mark and whitespace", map[string]string{"de.ts": "\ufeff\r\n\t " + xml}, nil, false},
		{"form feed", map[string]string{"de.ts": "\f" + xml}, nil, false},
		{"upper case extension", map[string]string{"DE.TS": xml}, nil, false},
		{"next to TypeScript", map[string]string{"app.ts": "export {};\n", "de.ts": xml, "types.d.ts": "export {};\n"}, []string{"app.ts", "types.d.ts"}, false},
		{"XML inside TypeScript", map[string]string{"app.ts": "const x = `" + xml + "`;\n"}, []string{"app.ts"}, false},
		{"empty", map[string]string{"app.ts": ""}, []string{"app.ts"}, false},
		{"other extensions", map[string]string{"app.tsx": xml, "pom.xml": xml}, []string{"app.tsx", "pom.xml"}, false},
		{"unreadable", map[string]string{"de.ts/child": ""}, []string{"de.ts"}, true},
		{"unreadable with another extension", map[string]string{"de.mts/child": ""}, []string{"de.mts"}, false},
		{"missing", nil, []string{"de.ts"}, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			dir := t.TempDir()
			regular := treetest.Write(t, dir, tc.files)
			if len(regular) == 0 {
				regular = tc.want
			}
			rep := &discardReporter{}
			got, ok := WithoutQtTranslations(language.GenerateArgs{Dir: dir, Rel: "pkg", RegularFiles: regular}, "demo", rep)
			if !slices.Equal(got, tc.want) {
				t.Errorf("files = %q, want %q", got, tc.want)
			}
			if ok == tc.fails || rep.Failed() != tc.fails {
				t.Errorf("ok = %v, failure reported = %v, want failure %v", ok, rep.Failed(), tc.fails)
			}
		})
	}
}
