package quality.testdata.jvm_owned

object KotlinIgnored {
    // the plugin needs it
    @Suppress("UNUSED_VARIABLE")
    fun above() {
        val hushedAbove = 1
    }

    @Suppress("UNUSED_VARIABLE") // the plugin needs it
    fun beside() {
        val hushedBeside = 1
    }

    fun reported() {
        val reportedValue = 1
    }
}
