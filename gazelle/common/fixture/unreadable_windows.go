package fixture

import (
	"syscall"
	"testing"
)

func MakeUnreadable(t testing.TB, name string) {
	t.Helper()
	path, err := syscall.UTF16PtrFromString(name)
	if err != nil {
		t.Fatal(err)
	}
	const unshared = 0
	handle, err := syscall.CreateFile(path, syscall.GENERIC_READ, unshared, nil, syscall.OPEN_EXISTING, syscall.FILE_ATTRIBUTE_NORMAL, 0)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if closeErr := syscall.CloseHandle(handle); closeErr != nil {
			t.Error(closeErr)
		}
	})
}
