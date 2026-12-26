import Twice

/// Declares `fuzzOne`.
@_cdecl("LLVMFuzzerTestOneInput")
public func fuzzOne(_: UnsafePointer<UInt8>, _ size: Int) -> CInt {
  twice(size) == size &+ size ? 0 : 1
}
