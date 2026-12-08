package dx.docs.dokka

import org.jetbrains.dokka.model.Documentable
import org.jetbrains.dokka.model.DocumentableSource
import org.jetbrains.dokka.model.WithSources

/** Locates declarations in the srcs and collects the reasons the run must fail. */
internal class Problems(private val files: SourceMap) {
    private val found = ArrayList<String>()

    /** The reasons found so far; the record is not written when any exist. */
    val messages: List<String>
        get() = found

    /** Records that [where] uses an unresolved type, when [name] is set. */
    fun checkType(
        name: String?,
        where: String,
    ) {
        if (name != null) {
            found.add("$where uses the unresolved type '$name'")
        }
    }

    /** The manifest path and line of [item], or null after recording why it has none. */
    fun locate(
        item: Documentable,
        qualified: String,
    ): Pair<String, Int>? {
        val sources = (item as? WithSources)?.sources
        val source: DocumentableSource = sources?.let { one(it) } ?: return null
        val exec = files.lookup(source.path)
        val line = source.computeLineNumber()
        return when {
            exec == null -> {
                found.add("$qualified is declared in ${source.path}, which is not one of the srcs")
                null
            }

            line == null || line < 1 -> {
                found.add("$qualified has no source line")
                null
            }

            else -> {
                exec to line
            }
        }
    }
}
