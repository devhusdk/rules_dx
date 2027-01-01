package warnings

/*
#warning careful
static int f(void) { return 1; }
*/
import "C"

// Answer returns one.
func Answer() int { return int(C.f()) }
