package poet

import io.kotest.core.spec.style.StringSpec
import org.junit.jupiter.api.Test

class MixedSpec : StringSpec({ "runs" {} })

class MixedMethods {
    @Test
    fun runs() = Unit
}
