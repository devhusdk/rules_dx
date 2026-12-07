package dx.docs.dokka

import org.jetbrains.dokka.base.signatures.SignatureProvider
import org.jetbrains.dokka.model.Documentable
import org.jetbrains.dokka.model.WithVisibility
import org.jetbrains.dokka.pages.ContentBreakLine
import org.jetbrains.dokka.pages.ContentNode
import org.jetbrains.dokka.pages.ContentText

internal fun isPublic(item: Documentable): Boolean {
    if (item !is WithVisibility) {
        return true
    }
    val all = item.visibility.values
    return all.isNotEmpty() && all.all { it.name == "public" }
}

internal fun SignatureProvider.text(item: Documentable): String = flatten(signature(item)).trim()

internal fun <V : Any> one(map: Map<*, V>): V? = map.values.firstOrNull()

private fun flatten(nodes: List<ContentNode>): String {
    val out = StringBuilder()
    for (node in nodes) {
        when (node) {
            is ContentText -> out.append(node.text)
            is ContentBreakLine -> out.append('\n')
            else -> out.append(flatten(node.children))
        }
    }
    return out.toString().replace('\u00a0', ' ')
}
