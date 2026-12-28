import Guided

/// Declares `fuzzGuided`.
@_cdecl("LLVMFuzzerTestOneInput")
public func fuzzGuided(_ data: UnsafePointer<UInt8>, _ size: Int) -> CInt {
  _ = unsafe parse(UnsafeBufferPointer(start: data, count: size))
  return 0
}
