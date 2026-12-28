package shop

import money.cents
import tax.Tax
import kotlin.test.Test

class CartTest {
    val tax = Tax()

    @Test
    fun total() {
        check(cents(filled().total()) == cents(Cart().total()) && cents(filled().total()) == 300)
    }
}
