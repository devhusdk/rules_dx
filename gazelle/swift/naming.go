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

var reservedNames = map[string]bool{
	"Any":             true,
	"Self":            true,
	"Swift":           true,
	"_":               true,
	"as":              true,
	"associatedtype":  true,
	"break":           true,
	"case":            true,
	"catch":           true,
	"class":           true,
	"continue":        true,
	"default":         true,
	"defer":           true,
	"deinit":          true,
	"do":              true,
	"else":            true,
	"enum":            true,
	"extension":       true,
	"fallthrough":     true,
	"false":           true,
	"fileprivate":     true,
	"for":             true,
	"func":            true,
	"guard":           true,
	"if":              true,
	"import":          true,
	"in":              true,
	"init":            true,
	"inout":           true,
	"internal":        true,
	"is":              true,
	"let":             true,
	"nil":             true,
	"operator":        true,
	"precedencegroup": true,
	"private":         true,
	"protocol":        true,
	"public":          true,
	"repeat":          true,
	"rethrows":        true,
	"return":          true,
	"self":            true,
	"static":          true,
	"struct":          true,
	"subscript":       true,
	"super":           true,
	"switch":          true,
	"throw":           true,
	"throws":          true,
	"true":            true,
	"try":             true,
	"typealias":       true,
	"var":             true,
	"where":           true,
	"while":           true,
}

func ModuleName(target string) string {
	parts := strings.FieldsFunc(target, func(r rune) bool { return !isIdentifier(r) })
	name := strings.Join(parts, "_")
	if name != "" && name[0] >= '0' && name[0] <= '9' || reservedNames[name] {
		return "_" + name
	}
	return name
}

func isIdentifier(r rune) bool {
	return r == '_' || r >= '0' && r <= '9' || r >= 'A' && r <= 'Z' || r >= 'a' && r <= 'z'
}
