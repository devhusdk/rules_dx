package area_test

import (
	"os"
	"runtime"
	"testing"

	area "rules_dx/go/tests/fixtures/wasm"
)

func TestBuildsForWASI(t *testing.T) {
	t.Parallel()
	if runtime.GOOS != "wasip1" || runtime.GOARCH != "wasm" {
		t.Fatalf("built for %s/%s", runtime.GOOS, runtime.GOARCH)
	}
}

func TestLinksALibrary(t *testing.T) {
	t.Parallel()
	if got := area.Area(6, 7); got != 42 {
		t.Fatalf("Area(6, 7) = %d", got)
	}
}

func TestSeesOnlyDeclaredVariables(t *testing.T) {
	t.Parallel()
	if got := os.Getenv("DX_WASI_DECLARED"); got != "declared" {
		t.Fatalf("DX_WASI_DECLARED = %q", got)
	}
	if got, ok := os.LookupEnv("TEST_TMPDIR"); ok {
		t.Fatalf("TEST_TMPDIR = %q", got)
	}
}

func TestReadsDeclaredData(t *testing.T) {
	t.Parallel()
	got, err := os.ReadFile(os.Getenv("DX_WASI_INPUT"))
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != "staged input\n" {
		t.Fatalf("input.txt = %q", got)
	}
}
