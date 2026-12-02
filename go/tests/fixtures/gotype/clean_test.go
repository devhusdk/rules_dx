package clean_test

import (
	"rules_dx/go/tests/fixtures/gotype/clean"
	"testing"
)

func TestGreeting(t *testing.T) {
	if clean.Greeting() == "" {
		t.Fatal("empty greeting")
	}
}
