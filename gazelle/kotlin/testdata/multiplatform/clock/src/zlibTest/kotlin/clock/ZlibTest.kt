package clock

class ZlibTest {
    fun inUtc() {
        withUtc { now() }
    }
}
