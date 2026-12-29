package main

import "C"

//export DxDoubled
func DxDoubled(value C.int) C.int {
	return value * 2
}

func main() {}
