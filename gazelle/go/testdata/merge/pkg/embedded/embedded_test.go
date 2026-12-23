package embedded

import (
	_ "embed"
	"testing"
)

//go:embed want.txt
var want string

func BenchmarkFiles(b *testing.B) {
	for b.Loop() {
		if _, err := Files.ReadFile("data.txt"); err != nil {
			b.Fatal(err)
		}
	}
}
