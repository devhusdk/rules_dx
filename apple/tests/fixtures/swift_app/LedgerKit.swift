import Foundation

/// Declares `Ledger`.
public struct Ledger {
  /// Declares `cents`.
  public private(set) var cents: [Int64] = []

  /// Declares `total`.
  public var total: Int64 {
    cents.reduce(0, +)
  }

  /// Creates a value.
  public init?(text: String) {
    for line in text.split(separator: "\n") {
      let trimmed: String = line.trimmingCharacters(in: .whitespaces)
      if trimmed.isEmpty {
        continue
      }
      let fields: [Substring] = trimmed.split(separator: " ")
      guard fields.count >= 2, let value = Int64(fields[fields.count - 1]) else {
        return nil
      }
      cents.append(value)
    }
  }

  /// Declares `add`.
  public mutating func add(cents value: Int64) {
    cents.append(value)
  }

  /// Declares `state`.
  public func state(platform: String, total: Int64) -> String {
    "platform=\(platform)\ntotal=\(total)\n"
  }
}
