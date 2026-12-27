package modfmt

import (
	"bytes"
	"flag"
	"io"
	"log"
	"os"
	"path/filepath"

	"golang.org/x/mod/modfile"
)

func Main(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("modfmt", flag.ContinueOnError)
	fs.SetOutput(stderr)
	check := fs.Bool("c", false, "exit 1 when a file is not formatted")
	list := fs.Bool("l", false, "list files that are not formatted")
	write := fs.Bool("w", false, "rewrite files in place")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	status := 0
	for _, path := range fs.Args() {
		src, err := os.ReadFile(path)
		if err != nil {
			log.New(stderr, "", 0).Printf("modfmt: %v", err)
			return 2
		}
		syntax, err := parse(path, src)
		if err != nil {
			log.New(stderr, "", 0).Printf("modfmt: %v", err)
			return 2
		}
		out := modfile.Format(syntax)
		if bytes.Equal(src, out) {
			continue
		}
		if *write {
			if err = os.WriteFile(path, out, 0o644); err != nil {
				log.New(stderr, "", 0).Printf("modfmt: %v", err)
				return 2
			}
		}
		if *list {
			log.New(stdout, "", 0).Println(path)
		}
		if *check {
			status = 1
		}
	}
	return status
}

func parse(path string, src []byte) (*modfile.FileSyntax, error) {
	if filepath.Base(path) == "go.work" {
		work, err := modfile.ParseWork(path, src, nil)
		if err != nil {
			return nil, err
		}
		return work.Syntax, nil
	}
	mod, err := modfile.Parse(path, src, nil)
	if err != nil {
		return nil, err
	}
	return mod.Syntax, nil
}
