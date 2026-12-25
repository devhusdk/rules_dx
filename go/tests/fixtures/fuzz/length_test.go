package fuzz

import "testing"

func FuzzLength(f *testing.F) {
	f.Add("ok")
	f.Fuzz(func(t *testing.T, text string) {
		if len(text) != len([]byte(text)) {
			t.Fatal("a string and its bytes differ in length")
		}
	})
}
