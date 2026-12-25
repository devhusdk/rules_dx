package swift

import (
	"strings"

	"github.com/devhusdk/rules_dx/gazelle/common"
)

var SupportedExts = []string{".swift"}

var TestSourceSuffixes = []string{"Tests"}

const (
	LibraryKind = "swift_library"
	BinaryKind  = "swift_binary"
	TestKind    = "swift_test"
)

func IsTestSource(name string) bool {
	return common.IsTestSource(name, SupportedExts, TestSourceSuffixes)
}

func DirTargetName(dir string) (string, error) { return common.DirTargetName(dir) }

func ModuleName(target string) string {
	parts := strings.FieldsFunc(target, func(r rune) bool { return !isIdentifier(r) })
	name := strings.Join(parts, "_")
	if name != "" && name[0] >= '0' && name[0] <= '9' {
		return "_" + name
	}
	return name
}

func isIdentifier(r rune) bool {
	return r == '_' || r >= '0' && r <= '9' || r >= 'A' && r <= 'Z' || r >= 'a' && r <= 'z'
}
