package common

import (
	"bytes"
	"path"
	"strings"
)

func Shebang(content []byte) string {
	line, found := bytes.CutPrefix(StripBOM(content), []byte("#!"))
	if !found {
		return ""
	}
	line, _, _ = bytes.Cut(line, []byte("\n"))
	words := strings.Fields(string(line))
	if len(words) == 0 {
		return ""
	}
	program := path.Base(words[0])
	if program == "env" {
		return envProgram(words[1:])
	}
	return program
}

func envProgram(words []string) string {
	words = skipEnvOptions(words)
	for _, word := range words {
		if !strings.Contains(word, "=") {
			return path.Base(word)
		}
	}
	return ""
}

func skipEnvOptions(words []string) []string {
	for len(words) > 0 && strings.HasPrefix(words[0], "-") {
		option := words[0]
		words = words[1:]
		if option == "--" {
			return words
		}
		name, value, attached := cutEnvOption(option)
		switch name {
		case "S", "split-string":
			if value != "" {
				words = append([]string{value}, words...)
			}
		case "C", "L", "P", "U", "a", "u", "argv0", "chdir", "unset":
			if !attached && len(words) > 0 {
				words = words[1:]
			}
		}
	}
	return words
}

func cutEnvOption(option string) (name, value string, attached bool) {
	if long, isLong := strings.CutPrefix(option, "--"); isLong {
		return strings.Cut(long, "=")
	}
	at := strings.IndexAny(option, "CLPSUau")
	if at < 0 {
		return "", "", false
	}
	return option[at : at+1], option[at+1:], at+1 < len(option)
}
