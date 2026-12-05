package core.quality.testdata

/** Builds greetings. */
object Greeter {
    /** Returns a greeting for [name]. */
    fun greet(name: String): String = "hello $name"
}

/** Names the planet. */
object Planet {
    /** The planet name. */
    const val NAME: String = "world"
}
