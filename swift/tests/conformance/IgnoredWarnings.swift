@available(*, deprecated)
func oldHushed() -> Int { 1 }

@available(*, deprecated)
func oldReported() -> Int { 1 }

@diagnose(DeprecatedDeclaration, as: ignored, reason: "the plugin needs it")
func hushed() -> Int { oldHushed() }

func reported() -> Int { oldReported() }
