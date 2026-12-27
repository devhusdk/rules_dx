package otp

import "testing"

func TestModules(t *testing.T) {
	for mod, app := range map[string]string{"lists": "stdlib", "gen_server": "stdlib", "crypto": "crypto", "ssl": "ssl"} {
		if got, ok := App(mod); !ok || got != app {
			t.Errorf("App(%q) = %q, %v, want %q", mod, got, ok, app)
		}
	}
	if IsModule("thoas") {
		t.Error("thoas is not an OTP module")
	}
	if !IsApp("ssl") || IsApp("thoas") {
		t.Error("IsApp mismatch")
	}
}
