package common

import (
	"bytes"
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strings"

	"github.com/bazelbuild/bazel-gazelle/language"
)

const qtTranslationHeadBytes = 512

func ReadHead(file string, limit int64) (head []byte, err error) {
	if err = CheckRegular(file); err != nil {
		return nil, err
	}
	opened, err := os.Open(file)
	if err != nil {
		return nil, err
	}
	defer func() { err = errors.Join(err, opened.Close()) }()
	return io.ReadAll(io.LimitReader(opened, limit))
}

func WithoutQtTranslations(args language.GenerateArgs, languageName string, rep Reporter) ([]string, bool) {
	files := make([]string, 0, len(args.RegularFiles))
	ok := true
	for _, name := range args.RegularFiles {
		if strings.EqualFold(filepath.Ext(name), ".ts") {
			head, err := ReadHead(filepath.Join(args.Dir, filepath.FromSlash(name)), qtTranslationHeadBytes)
			if err != nil && !errors.Is(err, fs.ErrNotExist) {
				FailRead(rep.Fail, languageName, args.Rel, name, err)
				ok = false
			}
			if isQtTranslation(head) {
				continue
			}
		}
		files = append(files, name)
	}
	return files, ok
}

func isQtTranslation(head []byte) bool {
	text := bytes.TrimLeft(StripBOM(head), " \t\r\n\f")
	return bytes.HasPrefix(text, []byte("<?xml")) || bytes.HasPrefix(text, []byte("<!DOCTYPE TS"))
}
