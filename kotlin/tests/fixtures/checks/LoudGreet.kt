package checks

/** Greets loudly. */
object LoudGreet {
    /** Returns a loud greeting for [name]. */
    fun greet(name: String): String = Loud.loud("hello $name")
}
