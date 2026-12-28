package corelist

import "testing"

func TestIsModule(t *testing.T) {
	for name, want := range map[string]bool{"strict": true, "Test::More": true, "File::Spec": true, "Text::CSV": false, "Inventory::Item": false} {
		if got := IsModule(name); got != want {
			t.Errorf("IsModule(%q) = %v, want %v", name, got, want)
		}
	}
}
