package main

import (
	"syscall/js"

	area "rules_dx/go/tests/fixtures/wasm"
)

func main() {
	js.Global().Set("area", js.FuncOf(func(_ js.Value, args []js.Value) any {
		return area.Area(args[0].Int(), args[1].Int())
	}))
	select {}
}
