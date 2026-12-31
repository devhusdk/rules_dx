@available(*, deprecated, message: "old")
func old() -> Int { 1 }
public func use() -> Int { old() }
