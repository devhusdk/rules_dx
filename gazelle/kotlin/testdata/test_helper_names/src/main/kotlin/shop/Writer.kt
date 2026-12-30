package shop

class Writer {
    fun flush(other: Any) {
        (other as Writer).root()
    }
}
