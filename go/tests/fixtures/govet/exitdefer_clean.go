/* Package govet is a govet fixture. */
package govet

import (
	"errors"
	"log"
	"os"
)

func inTemp(work func(dir string) error) (err error) {
	dir, err := os.MkdirTemp("", "govet")
	if err != nil {
		return err
	}
	defer func() { err = errors.Join(err, os.RemoveAll(dir)) }()
	return work(dir)
}

func InTemp(work func(dir string) error) {
	if err := inTemp(work); err != nil {
		log.Fatal(err)
	}
}
