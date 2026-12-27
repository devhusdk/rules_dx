package lg_test

import (
	"testing"

	lg "rules_dx/go/tests/fixtures/xtest_helper"
	"rules_dx/go/tests/fixtures/xtest_helper/hook"
)

func TestHelperSharesTheLibraryUnderTest(t *testing.T) {
	if got := hook.N(&lg.Logger{N: 1}); got != 1 {
		t.Fatalf("N = %d, want 1", got)
	}
}
