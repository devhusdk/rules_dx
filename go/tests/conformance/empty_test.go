package conformance

import "testing"

func greeting(t *testing.T) string {
	t.Helper()
	return Greet("world")
}

var _ = greeting
