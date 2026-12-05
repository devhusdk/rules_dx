package tests.fixtures.fuzz

/** Parse fuzz. */
object ParseFuzz {
    /** Fuzzer test one input. */
    @JvmStatic
    fun fuzzerTestOneInput(data: ByteArray) {
        val marker = "fuz".toByteArray(Charsets.UTF_8)
        check(!data.copyOf(marker.size).contentEquals(marker)) {
            "planted crash"
        }
    }
}
