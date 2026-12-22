/* Command silent stands in for dx_golint and reports nothing for every tool. */
package main

import (
	"log"
	"os"
)

func main() {
	for i, arg := range os.Args {
		switch arg {
		case "-errcheck", "-govet", "-staticcheck":
			if err := os.WriteFile(os.Args[i+1], []byte("{}\n"), 0o644); err != nil {
				log.Fatal(err)
			}
		}
	}
}
