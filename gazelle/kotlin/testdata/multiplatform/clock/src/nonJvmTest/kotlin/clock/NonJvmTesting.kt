package clock

actual fun <T> withUtc(block: () -> T): T = block()
