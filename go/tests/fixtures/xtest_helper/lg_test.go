package lg_test

import (
	"rules_dx/go/tests/fixtures/xtest_helper/hook"
	"testing"

	lg "rules_dx/go/tests/fixtures/xtest_helper"
)

func TestHelperSharesTheLibraryUnderTest(t *testing.T) {
	if got := hook.N(&lg.Logger{N: 1}); got != 1 {
		t.Fatalf("N = %d, want 1", got)
	}
}
