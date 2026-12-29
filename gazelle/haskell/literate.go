package haskell

import (
	"regexp"
	"strings"
)

const (
	codeBegin = `\begin{code}`
	codeEnd   = `\end{code}`
	birdTrack = "> "
)

var (
	plainHeader = regexp.MustCompile(`(?m)^(module|import)\s`)
	birdHeader  = regexp.MustCompile(`(?m)^>\s*(module|import)\s`)
	blockStart  = regexp.MustCompile(`(?m)^\\begin\{code\}`)
)

func unliterate(s string) string {
	if !blockStart.MatchString(s) && (plainHeader.MatchString(s) || !birdHeader.MatchString(s)) {
		return s
	}
	lines := strings.Split(s, "\n")
	inBlock := false
	for i, line := range lines {
		switch {
		case strings.HasPrefix(line, codeBegin):
			inBlock, line = true, ""
		case strings.HasPrefix(line, codeEnd):
			inBlock, line = false, ""
		case inBlock:
		case strings.HasPrefix(line, birdTrack):
			line = " " + line[1:]
		default:
			line = ""
		}
		lines[i] = line
	}
	return strings.Join(lines, "\n")
}
