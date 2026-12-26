package checks

import (
	"strings"
	"testing"
)

func FuzzGreet(f *testing.F) {
	f.Add("world")
	f.Fuzz(func(t *testing.T, name string) {
		if !strings.HasSuffix(Greet(name), name) {
			t.Errorf("Greet(%q) lost the name", name)
		}
	})
}

func BenchmarkGreet(b *testing.B) {
	for b.Loop() {
		Greet("world")
	}
}
