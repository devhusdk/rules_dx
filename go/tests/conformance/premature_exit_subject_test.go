package conformance

import (
	"os"
	"os/exec"
	"syscall"
	"testing"
)

func TestChildProcessMayExit(t *testing.T) {
	if os.Getenv("CHILD_PROCESS") != "" {
		os.Exit(0)
	}
	program, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	child := exec.Command(program, "-test.run=^TestChildProcessMayExit$")
	child.Env = append(os.Environ(), "CHILD_PROCESS=1")
	if output, err := child.CombinedOutput(); err != nil {
		t.Fatalf("child process: %v\n%s", err, output)
	}
}

func TestExitsEarly(t *testing.T) {
	if os.Getenv("EXIT_EARLY") == "" {
		return
	}
	if os.Getenv("EXIT_WITH") == "syscall" {
		syscall.Exit(0)
	}
	os.Exit(0)
}
