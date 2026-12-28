package shop

data class Price(val cents: Int)

class PriceTest {
    @org.junit.Test
    fun rounds() = Price(1)
}
