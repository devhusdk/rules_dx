package third_party

import (
	"testing"

	"github.com/pkg/errors"
)

func TestWrapKeepsCause(t *testing.T) {
	t.Parallel()
	cause := errors.New("cause")
	if err := Wrap(cause); !errors.Is(err, cause) {
		t.Fatalf("errors.Is(%v, cause) = false", err)
	}
}
