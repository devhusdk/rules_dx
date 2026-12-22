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
  let fnvOffsetBasis: UInt32 = 0x811C_9DC5
  return text.utf8.reduce(fnvOffsetBasis, ledger_digest_step)
}
