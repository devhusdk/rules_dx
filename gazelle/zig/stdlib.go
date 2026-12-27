package zig

var stdlibModules = map[string]bool{
	"bazel_builtin": true,
	"builtin":       true,
	cModule:         true,
	"root":          true,
	"std":           true,
}

func IsStdLib(name string) bool { return stdlibModules[name] }
