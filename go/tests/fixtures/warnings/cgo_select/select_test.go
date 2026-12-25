package cgoselect

import "testing"

func TestAnswer(t *testing.T) {
	t.Parallel()
	if got := Answer(); got != 42 {
		t.Fatalf("Answer() = %d, want 42", got)
	}
}
