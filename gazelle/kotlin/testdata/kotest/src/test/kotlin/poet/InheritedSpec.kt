package poet

import io.kotest.matchers.shouldBe

class InheritedSpec : BaseSpec() {
    init {
        "adds" {
            1 + 1 shouldBe 2
        }
    }
}
