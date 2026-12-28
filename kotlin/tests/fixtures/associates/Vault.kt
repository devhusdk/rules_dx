package fixtures.associates

/** Keeps a number to itself. */
class Vault(private val number: Int) {
    internal fun open(): Int = number
}
