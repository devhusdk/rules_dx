package kept

import money.cents
import shop.Cart
import kotlin.test.Test

class KeptTest {
    @Test
    fun converts() {
        check(cents(1) == 100 && Cart().total() == 3)
    }
}
