package common

import (
	"bytes"
	"encoding/xml"
	"errors"
	"io"
	"strings"

	"golang.org/x/net/html/charset"
)

func NewXMLDecoder(content []byte) *xml.Decoder {
	for mark, label := range map[string]string{"\xff\xfe": "utf-16le", "\xfe\xff": "utf-16be"} {
		if text, ok := bytes.CutPrefix(content, []byte(mark)); ok {
			encoding, _ := charset.Lookup(label)
			decoder := xml.NewDecoder(encoding.NewDecoder().Reader(bytes.NewReader(text)))
			decoder.CharsetReader = func(_ string, decoded io.Reader) (io.Reader, error) { return decoded, nil }
			return decoder
		}
	}
	decoder := xml.NewDecoder(bytes.NewReader(content))
	decoder.CharsetReader = func(label string, input io.Reader) (io.Reader, error) {
		if _, name := charset.Lookup(label); strings.HasPrefix(name, "utf-16") {
			return nil, errors.New("the content is not UTF-16")
		}
		return charset.NewReaderLabel(label, input)
	}
	return decoder
}
