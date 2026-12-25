package empty

import "testing"

func TestSkipped(t *testing.T) {
	t.Parallel()
	t.Skip("nothing to run here")
}
