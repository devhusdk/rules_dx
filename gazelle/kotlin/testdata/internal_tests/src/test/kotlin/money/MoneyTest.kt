package money

import kotlin.test.Test

class MoneyTest {
    @Test
    fun converts() {
        check(cents(1) == 100)
    }
}
