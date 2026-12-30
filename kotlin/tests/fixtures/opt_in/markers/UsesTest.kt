package markers

/** Fails unless both greetings agree. */
fun main() {
    check(greet("world") == greetWorld())
}
