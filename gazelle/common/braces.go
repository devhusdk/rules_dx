package common

import "bytes"

func UnbalancedBraces(src []byte) bool {
	depth := 0
	for i := 0; i < len(src); i++ {
		switch src[i] {
		case '\\':
			i++
		case '`':
			run := len(src[i:]) - len(bytes.TrimLeft(src[i:], "`"))
			if end := bytes.Index(src[i+run:], src[i:i+run]); end >= 0 {
				i += run + end
			}
			i += run - 1
		case '<':
			if bytes.HasPrefix(src[i:], []byte("<!--")) {
				if end := bytes.Index(src[i:], []byte("-->")); end >= 0 {
					i += end + 2
				}
			}
		case '{':
			depth++
		case '}':
			if depth == 0 {
				return true
			}
			depth--
		}
	}
	return depth != 0
}
