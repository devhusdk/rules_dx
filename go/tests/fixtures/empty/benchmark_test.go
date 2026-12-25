package empty

import "testing"

func BenchmarkNothing(b *testing.B) {
	for b.Loop() {
		b.Name()
	}
}
