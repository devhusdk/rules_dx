//go:build !windows

package fixture

import (
	"os"
	"testing"
)

func MakeUnreadable(t testing.TB, name string) {
	t.Helper()
	if os.Geteuid() == 0 {
		t.Skip("root reads every file")
	}
	if err := os.Chmod(name, 0); err != nil {
		t.Fatal(err)
	}
}
