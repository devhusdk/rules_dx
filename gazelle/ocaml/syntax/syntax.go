package syntax

import (
	"slices"
	"strings"
	"sync"

	ts "github.com/odvcencio/gotreesitter"
	"github.com/odvcencio/gotreesitter/grammars/ocaml"
)

var Grammar = sync.OnceValue(func() *ts.Language { return ocaml.Language() })

const interfacePrefix = "module type Dx_interface = sig\n"

func InterfaceSource(content []byte) []byte {
	return slices.Concat([]byte(interfacePrefix), content, []byte("\nend\n"))
}

func ModuleName(stem string) string {
	if stem == "" {
		return ""
	}
	return strings.ToUpper(stem[:1]) + stem[1:]
}
