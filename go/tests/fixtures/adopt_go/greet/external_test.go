package greet_test

import "testing"

func TestExternalPlaceholder(t *testing.T) {
	t.Parallel()
	if got := "hello world"; got != "hello world" {
		t.Fatal("unreachable")
	}
}
