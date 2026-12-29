package demo

import org.junit.jupiter.api.Test

abstract class Shared {
    @Test
    fun shared() {}
}

class InheritTest : Shared()

class SecondInheritTest : Shared()
