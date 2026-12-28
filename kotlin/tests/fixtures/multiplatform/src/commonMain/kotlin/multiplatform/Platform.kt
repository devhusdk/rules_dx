package multiplatform

/** The runtime this code runs on. */
expect class Platform() {
    /** Its name. */
    val name: String
}

/** A greeting with the name of the runtime. */
fun greeting(): String = "Hello from ${Platform().name}"
