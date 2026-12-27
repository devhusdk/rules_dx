package otp

import (
	_ "embed"
	"strings"
)

//go:embed modules.txt
var modulesText string

var modules = parse(modulesText)

func parse(text string) map[string]string {
	out := make(map[string]string)
	for line := range strings.SplitSeq(text, "\n") {
		fields := strings.Fields(line)
		if len(fields) == 2 {
			out[fields[0]] = fields[1]
		}
	}
	return out
}

func IsModule(name string) bool {
	_, ok := modules[name]
	return ok
}

func App(name string) (string, bool) {
	app, ok := modules[name]
	return app, ok
}

func IsApp(app string) bool {
	for _, a := range modules {
		if a == app {
			return true
		}
	}
	return false
}
