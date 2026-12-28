/// A name from before the current one.
@available(*, deprecated)
public func former() {}

/// A point that stays where it is made.
@diagnose(ExplicitSendable, as: ignored, reason: "stays on one actor")
public struct Point {}

/// A shape to draw.
public protocol Shape {}

/// Draws a shape.
@diagnose(ExistentialAny, as: ignored, reason: "written before any")
public func draw(_: Shape) {}

/// Calls the former name.
@diagnose(DeprecatedDeclaration, as: ignored, reason: "kept until removed")
public func callFormer() {
  former()
}

/// Reads the number at a pointer.
@diagnose(StrictMemorySafety, as: ignored, reason: "the caller owns the pointer")
public func first(_ pointer: UnsafePointer<Int>) -> Int {
  pointer.pointee
}

/// The number of draws.
public nonisolated(unsafe) var draws = 0
