package dispatch

import (
	"os"
	"runtime/debug"
)

const gcPercent = 400

func init() {
	relaxGC(os.LookupEnv, debug.SetGCPercent)
}

func relaxGC(lookup func(string) (string, bool), set func(int) int) {
	if _, chosen := lookup("GOGC"); !chosen {
		set(gcPercent)
	}
}
