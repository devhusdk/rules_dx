package conformance

import org.junit.Assert

/** Main. */
fun main() {
    val greeting = "hello lock"
    Assert.assertTrue(greeting.startsWith("hello"))
    println(greeting)
}
