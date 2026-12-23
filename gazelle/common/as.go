package common

import (
	"fmt"
	"reflect"
)

func As[T any](value any) T {
	typed, ok := value.(T)
	if !ok {
		var zero T
		return zero
	}
	return typed
}

func MustAs[T any](value any) T {
	typed, ok := value.(T)
	if !ok {
		panic(fmt.Sprintf("got a %T, want a %v", value, reflect.TypeFor[T]()))
	}
	return typed
}
