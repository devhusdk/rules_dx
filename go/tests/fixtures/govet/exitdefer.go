/* Package govet is a govet fixture. */
package govet

import (
	"log"
	"os"
)

func InTemp(work func(dir string) error) {
	dir, err := os.MkdirTemp("", "govet")
	if err != nil {
		log.Fatal(err)
	}
	defer os.RemoveAll(dir)
	if err = work(dir); err != nil {
		log.Fatal(err)
	}
}
