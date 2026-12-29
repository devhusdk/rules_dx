package rust

import "testing"

func TestCachedFactsAreNotChangedByTheCrateThatLoadsThem(t *testing.T) {
	read := func(string) ([]byte, error) { return []byte("use a::B;\nmod child;\n"), nil }

	underTest := newCrateSources(read)
	underTest.untested = true
	first, err := underTest.facts("src/lib.rs", "src/lib.rs")
	if err != nil {
		t.Fatal(err)
	}
	first.TestOnly = true
	first.Uses[0].CfgTest = true
	first.Modules[0].CfgTest = true

	second, err := newCrateSources(read).facts("src/lib.rs", "src/lib.rs")
	if err != nil {
		t.Fatal(err)
	}
	if second.TestOnly || second.Uses[0].CfgTest || second.Modules[0].CfgTest {
		t.Errorf("facts of the second crate = %+v", second)
	}
}
