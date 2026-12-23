package common

import (
	"fmt"
	"reflect"
)

// As returns value as a T, or the zero T when value holds anything else.
func As[T any](value any) T {
	typed, ok := value.(T)
	if !ok {
		var zero T
		return zero
	}
	return typed
}

// MustAs returns value as a T and panics when value holds anything else.
func MustAs[T any](value any) T {
	typed, ok := value.(T)
	if !ok {
		panic(fmt.Sprintf("got a %T, want a %v", value, reflect.TypeFor[T]()))
	}
	return typed
}
