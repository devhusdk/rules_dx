// Package golint is a lint fixture.
package golint

import (
	"fmt"
	"rules_dx/go/tests/fixtures/golint/base"

	toml "github.com/pelletier/go-toml/v2"
)

func Clean(data []byte) error {
	if err := base.Do(); err != nil {
		return err
	}
	var v map[string]any
	if err := toml.Unmarshal(data, &v); err != nil {
		return err
	}
	fmt.Println(v)
	return nil
}
