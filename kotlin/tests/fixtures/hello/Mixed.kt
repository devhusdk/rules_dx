// Kotlin source that calls Java from the same kotlin_library.
package hello

/** Mixed. */
object Mixed {
    /** Greet. */
    fun greet(name: String): String = Greeter.greet(name)
}
