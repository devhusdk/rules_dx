public import Foundation

/// Declares `Greeting`.
@objc(DXGreeting)
public final class Greeting: NSObject, Sendable {
  /// Declares `text`.
  @objc public static func text() -> String {
    "hello"
  }
}
