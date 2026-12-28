package elixir

import (
	"strings"
	"testing"
)

func TestStdlibList(t *testing.T) {
	for _, want := range []string{"Kernel", "GenServer", "ExUnit.Case", "Logger", "Mix.Project", "String.Chars", "crypto", "elixir_utils", "erlang"} {
		if !IsStdLib(want) {
			t.Errorf("IsStdLib(%q) = false", want)
		}
	}
	for _, not := range []string{"String.Utils", "Jason", "Elixir.Kernel", "jsx"} {
		if IsStdLib(not) {
			t.Errorf("IsStdLib(%q) = true", not)
		}
	}
}

func TestCandidates(t *testing.T) {
	got := strings.Join(Candidates("Jason.Encoder.Any"), ",")
	if got != "Jason.Encoder,Jason" {
		t.Fatalf("Candidates = %s", got)
	}
	if c := Candidates("Jason"); len(c) != 0 {
		t.Fatalf("Candidates(Jason) = %v", c)
	}
}
