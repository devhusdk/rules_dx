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
	if path.Base(words[0]) != "env" {
		return path.Base(words[0])
	}
	for _, word := range words[1:] {
		word = strings.TrimPrefix(word, "-S")
		if word != "" && !strings.HasPrefix(word, "-") && !strings.Contains(word, "=") {
			return path.Base(word)
		}
	}
	return ""
}
