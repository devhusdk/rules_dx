package checks

/** Fuzzes the greeting. */
object GreetFuzz {
    /** Checks one input. */
    @JvmStatic
    fun fuzzerTestOneInput(data: ByteArray) {
        val name = data.toString(Charsets.UTF_8)
        check(Greet.hello(name).endsWith(name)) { "the greeting lost the name" }
    }
}
