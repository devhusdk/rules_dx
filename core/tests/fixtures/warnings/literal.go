package warnings

/*
static int f(void) { return 1.5; }
*/
import "C"

// Answer returns one.
func Answer() int { return int(C.f()) }
