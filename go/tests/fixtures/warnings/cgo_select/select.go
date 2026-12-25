package cgoselect

// #warning "a C warning"
// static int answer(void) { return 42; }
import "C"

func Answer() int {
	return int(C.answer())
}
