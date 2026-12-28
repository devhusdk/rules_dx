package demo

import org.junit.jupiter.api.Test

abstract class Base {
    @Test
    fun shared() {}
}

class HelperTest : Base()

data class Fixture(val size: Int)

interface Clock
