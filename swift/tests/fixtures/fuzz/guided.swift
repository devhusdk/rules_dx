/// Stops the program on input that starts with "dxsw", which only guided fuzzing reaches.
public func parse(_ bytes: UnsafeBufferPointer<UInt8>) -> Int {
  for (index, want) in "dxsw".utf8.enumerated()
  where unsafe index >= bytes.count || bytes[index] != want {
    return index
  }
  fatalError("planted crash")
}
