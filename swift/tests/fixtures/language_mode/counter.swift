import Foundation

/// Declares `greetingsSent`.
public var greetingsSent = 0

/// Declares `nextGreeting`.
public func nextGreeting() -> URL? {
  greetingsSent += 1
  return URL(string: "https://example.com/\(greetingsSent)")
}
