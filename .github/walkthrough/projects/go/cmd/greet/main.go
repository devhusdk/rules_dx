package main

import (
	"fmt"

	"example.com/greet/hello"
)

func main() {
	fmt.Println(hello.Greet("world"), hello.ID())
}
