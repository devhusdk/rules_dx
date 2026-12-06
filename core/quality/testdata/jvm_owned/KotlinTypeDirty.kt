package quality.testdata.jvm_owned

/** Holds a nullable list whose unsafe call only detekt type resolution can see. */
object KotlinTypeDirty {
    /** Returns the first entry. */
    fun first(values: List<String>?): String = values!![0]
}
