package errcheck

import "os"

func unusedHelper() int {
	return 1
}

func Save(path string) {
	f, _ := os.Create(path)
	f.WriteString("hello")
	f.Close()
}
