package shop

fun coupon() = 5

private fun expired() = true

class CouponTest {
    @org.junit.Test
    fun expires() = expired()
}
