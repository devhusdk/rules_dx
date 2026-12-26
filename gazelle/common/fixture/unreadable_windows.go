package fixture

import (
	"math"
	"os"
	"syscall"
	"testing"
)

var lockFile = syscall.NewLazyDLL("kernel32.dll").NewProc("LockFile")

func MakeUnreadable(t testing.TB, name string) {
	t.Helper()
	file, err := os.Open(name)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if closeErr := file.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	})
	if locked, _, lockErr := lockFile.Call(file.Fd(), 0, 0, math.MaxUint32, math.MaxInt32); locked == 0 {
		t.Fatal(lockErr)
	}
	if _, err = os.ReadFile(name); err == nil {
		t.Fatalf("%s is still readable", name)
	}
}
