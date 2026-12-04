package greet_test

import (
	"testing"

	"example.com/adopt-go/greet"
)

func TestExternalPackageSeesExportedAPI(t *testing.T) {
	t.Parallel()
	if got, want := greet.Hello("world"), "hello world"; got != want {
		t.Fatalf("Hello(world) = %q, want %q", got, want)
	}
}
