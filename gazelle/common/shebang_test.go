package common

import (
	"encoding/json"
	"os"
	"testing"
)

func TestShebang(t *testing.T) {
	raw, err := os.ReadFile("testdata/shebang_cases.json")
	if err != nil {
		t.Fatal(err)
	}
	var cases []struct{ Content, Program string }
	if err = json.Unmarshal(raw, &cases); err != nil {
		t.Fatal(err)
	}
	for _, tc := range cases {
		if got := Shebang([]byte(tc.Content)); got != tc.Program {
			t.Errorf("Shebang(%q) = %q, want %q", tc.Content, got, tc.Program)
		}
	}
}
