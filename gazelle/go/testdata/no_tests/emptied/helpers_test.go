package emptied

import (
	"os"
	"testing"
)

func TestMain(m *testing.M) {
	os.Exit(m.Run())
}

func want(t *testing.T) string {
	t.Helper()
	return "emptied"
}
