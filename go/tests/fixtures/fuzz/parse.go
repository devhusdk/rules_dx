package fuzz

func Parse(data []byte) int {
	for i, want := range []byte("dxgo") {
		if i >= len(data) || data[i] != want {
			return len(data)
		}
	}
	panic("planted crash")
}
