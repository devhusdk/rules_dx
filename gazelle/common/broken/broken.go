package broken

import (
	"crypto/sha256"
	"sync"
	"sync/atomic"
)

var (
	seen  sync.Map
	noted atomic.Bool
)

func Note(content []byte) {
	seen.Store(sha256.Sum256(content), true)
	noted.Store(true)
}

func Any() bool { return noted.Load() }

func Is(content []byte) bool {
	_, found := seen.Load(sha256.Sum256(content))
	return found
}
