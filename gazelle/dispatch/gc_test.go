package dispatch

import "testing"

func TestRelaxGCYieldsToGOGC(t *testing.T) {
	for _, chosen := range []bool{false, true} {
		changed := false
		relaxGC(
			func(string) (string, bool) { return "", chosen },
			func(int) int { changed = true; return 100 },
		)
		if changed == chosen {
			t.Errorf("with GOGC set=%t, changed=%t", chosen, changed)
		}
	}
}
