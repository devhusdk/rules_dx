/// A length unit.
public enum Unit {
  /// Centimetres.
  case centimetre
  /// Millimetres.
  case millimetre
}

/// A radius in metres.
public typealias Radius = Double

/// Converts a length to metres.
public func metres(_ value: Double, in unit: Unit) -> Double {
  switch unit {
  case .centimetre:
    return value / 100

  case .millimetre:
    return value / 1_000
  }
}
