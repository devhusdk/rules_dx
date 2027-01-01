package warnings

/** Calls. */
object DeprecatedCall {
    /** Calls. */
    @Deprecated("old") fun old(): Int = 1

    /** Uses. */
    fun use(): Int = old()
}
