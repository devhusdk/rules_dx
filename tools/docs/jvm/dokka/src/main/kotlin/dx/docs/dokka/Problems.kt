package dx.docs.dokka

import org.jetbrains.dokka.model.Documentable
import org.jetbrains.dokka.model.DocumentableSource
import org.jetbrains.dokka.model.Projection
import org.jetbrains.dokka.model.WithSources

internal class Problems(private val files: SourceMap) {
    private val found = ArrayList<String>()

    val messages: List<String>
        get() = found

    fun checkType(
        type: Projection?,
        where: String,
    ) {
        val name = Types.unresolved(type) ?: return
        found.add("$where uses the unresolved type '$name'")
    }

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
