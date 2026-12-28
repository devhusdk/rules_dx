package poet

import io.kotest.core.spec.style.StringSpec
import io.kotest.matchers.shouldBe

class NamesSpec : StringSpec({
    "is a spec" {
        (TypeSpec() is Spec) shouldBe true
    }
})
