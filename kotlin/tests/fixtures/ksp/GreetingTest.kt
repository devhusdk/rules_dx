package ksp

import org.junit.Assert.assertEquals
import org.junit.Test

internal class GreetingTest {
    @Test
    fun theProcessorWritesTheGreeting() {
        assertEquals("hello", greeting())
    }
}
