package poet

import io.kotest.matchers.shouldBe
import org.junit.jupiter.api.Test

class MatcherTest {
    @Test
    fun adds() {
        1 + 1 shouldBe 2
    }
}
