package hello

import (
	"fmt"

	"github.com/google/uuid"
)

func Greet(name string) string {
	return fmt.Sprintf("Hello, %s!", name)
}

func ID() string {
	return uuid.NewString()
}
