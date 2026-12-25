package mixed

import "testing"

func FuzzName(f *testing.F) {
	f.Fuzz(func(t *testing.T, _ string) {
		if Name() != want(t) {
			t.Fail()
		}
	})
}
