package main

import "testing"

func TestBootModules(t *testing.T) {
	const dump = `name:                 owner
visibility:           public
exposed-modules:
    Data.Own Data.Shared

hidden-modules:       Data.Hidden
---
name:                 again
exposed-modules:
    Data.Again, Data.Own from owner-1.0-inplace:Data.Own

---
name:                 base
exposed-modules:
    Prelude, Data.Shared from owner-1.0-inplace:Data.Shared
---
name:                 rts
`
	got, err := bootModules(dump)
	if err != nil {
		t.Fatal(err)
	}
	if want := "Data.Again again\nData.Own owner\nData.Shared base\nPrelude base\n"; got != want {
		t.Errorf("bootModules = %q, want %q", got, want)
	}
	for name, dump := range map[string]string{
		"no name":    "exposed-modules: A\n",
		"two owners": "name: a\nexposed-modules: M\n---\nname: b\nexposed-modules: M\n",
	} {
		if text, failure := bootModules(dump); failure == nil {
			t.Errorf("%s: no error, but %q", name, text)
		}
	}
}
