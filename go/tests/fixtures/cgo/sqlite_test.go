package sqlite_test

import (
	"database/sql"
	"os"
	"os/exec"
	"path/filepath"
	"testing"

	_ "github.com/mattn/go-sqlite3"
)

func TestSQLiteKeepsARow(t *testing.T) {
	database, err := sql.Open("sqlite3", ":memory:")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if closeErr := database.Close(); closeErr != nil {
			t.Error(closeErr)
		}
	})
	database.SetMaxOpenConns(1)
	_, err = database.ExecContext(t.Context(), "CREATE TABLE greetings (text TEXT); INSERT INTO greetings VALUES ('hello')")
	if err != nil {
		t.Fatal(err)
	}
	var text string
	err = database.QueryRowContext(t.Context(), "SELECT text FROM greetings").Scan(&text)
	if err != nil {
		t.Fatal(err)
	}
	if text != "hello" {
		t.Fatalf("got %q", text)
	}
}

func TestRustDataProgramRuns(t *testing.T) {
	program, err := filepath.Abs(filepath.Base(os.Getenv("GREETER")))
	if err != nil {
		t.Fatal(err)
	}
	output, err := exec.CommandContext(t.Context(), program).Output()
	if err != nil {
		t.Fatal(err)
	}
	if string(output) != "hello" {
		t.Fatalf("got %q", output)
	}
}
