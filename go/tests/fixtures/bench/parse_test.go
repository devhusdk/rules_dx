package bench

import "testing"

func BenchmarkParse(b *testing.B) {
	data := []byte("a,b,c")
	for i := 0; i < b.N; i++ {
		Parse(data)
	}
}

func BenchmarkQuoted(b *testing.B) {
	b.Run(`name "x" \y`, func(b *testing.B) {
		for i := 0; i < b.N; i++ {
			Parse([]byte("a"))
		}
	})
}
