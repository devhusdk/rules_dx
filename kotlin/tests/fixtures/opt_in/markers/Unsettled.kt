package markers

/** Marks an API that may still change. */
@RequiresOptIn(level = RequiresOptIn.Level.ERROR) annotation class Unsettled

/** A greeting of [name] that callers have to opt in to. */
@Unsettled fun greet(name: String): String = "hello $name"
