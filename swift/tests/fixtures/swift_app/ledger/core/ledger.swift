import CDigest

/// Declares `Entry`.
public struct Entry: Equatable, Sendable {
  /// Declares `name`.
  public let name: String
  /// Declares `cents`.
  public let cents: Int

  /// Creates a value.
  public init(name: String, cents: Int) {
    self.name = name
    self.cents = cents
  }
}

/// Declares `total`.
public func total(_ entries: [Entry]) -> Int {
  entries.reduce(0) { $0 + $1.cents }
}

/// Declares `digest`.
public func digest(_ text: String) -> UInt32 {
  let bytes: [UInt8] = Array(text.utf8)
  return bytes.withUnsafeBufferPointer { ledger_digest($0.baseAddress, $0.count) }
}
