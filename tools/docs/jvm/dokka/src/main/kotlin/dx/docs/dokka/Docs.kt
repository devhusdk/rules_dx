package dx.docs.dokka

import org.jetbrains.dokka.model.doc.A
import org.jetbrains.dokka.model.doc.Author
import org.jetbrains.dokka.model.doc.B
import org.jetbrains.dokka.model.doc.BlockQuote
import org.jetbrains.dokka.model.doc.Br
import org.jetbrains.dokka.model.doc.CodeBlock
import org.jetbrains.dokka.model.doc.CodeInline
import org.jetbrains.dokka.model.doc.Constructor
import org.jetbrains.dokka.model.doc.CustomDocTag
import org.jetbrains.dokka.model.doc.CustomTagWrapper
import org.jetbrains.dokka.model.doc.Deprecated
import org.jetbrains.dokka.model.doc.Description
import org.jetbrains.dokka.model.doc.DocTag
import org.jetbrains.dokka.model.doc.DocumentationLink
import org.jetbrains.dokka.model.doc.DocumentationNode
import org.jetbrains.dokka.model.doc.Em
import org.jetbrains.dokka.model.doc.H1
import org.jetbrains.dokka.model.doc.H2
import org.jetbrains.dokka.model.doc.H3
import org.jetbrains.dokka.model.doc.H4
import org.jetbrains.dokka.model.doc.H5
import org.jetbrains.dokka.model.doc.H6
import org.jetbrains.dokka.model.doc.HorizontalRule
import org.jetbrains.dokka.model.doc.I
import org.jetbrains.dokka.model.doc.Li
import org.jetbrains.dokka.model.doc.Ol
import org.jetbrains.dokka.model.doc.P
import org.jetbrains.dokka.model.doc.Param
import org.jetbrains.dokka.model.doc.Property
import org.jetbrains.dokka.model.doc.Receiver
import org.jetbrains.dokka.model.doc.Return
import org.jetbrains.dokka.model.doc.Sample
import org.jetbrains.dokka.model.doc.See
import org.jetbrains.dokka.model.doc.Since
import org.jetbrains.dokka.model.doc.Strong
import org.jetbrains.dokka.model.doc.Suppress
import org.jetbrains.dokka.model.doc.TagWrapper
import org.jetbrains.dokka.model.doc.Text
import org.jetbrains.dokka.model.doc.Throws
import org.jetbrains.dokka.model.doc.Ul
import org.jetbrains.dokka.model.doc.Version

internal data class Doc(
    val body: String,
    val params: Map<String, String>,
    val returns: String?,
) {
    companion object {
        val EMPTY = Doc("", emptyMap(), null)
    }
}

internal object Docs {
    private const val BREAK = "\n\n"
    private val MAX_BLANKS = Regex("\n{3,}")

    fun render(node: DocumentationNode?): Doc {
        if (node == null) {
            return Doc.EMPTY
        }
        val parts = Parts()
        for (tag in node.children) {
            parts.add(tag, blocks(tag.root.children).trim())
        }
        return Doc(tidy(parts.body()), parts.params, parts.returns)
    }

    private class Parts {
        val params = LinkedHashMap<String, String>()
        var returns: String? = null
        private val description = StringBuilder()
        private var deprecated: String? = null
        private var since: String? = null
        private val thrown = ArrayList<String>()
        private val seen = ArrayList<String>()

        fun add(
            tag: TagWrapper,
            text: String,
        ) {
            when (tag) {
                is Description -> description.append(text)
                is Param -> params[tag.name] = text
                is Return -> returns = text
                is Deprecated -> deprecated = text
                is Since -> since = text
                is Throws -> thrown.add(entry(tag.name, text))
                is See -> seen.add(entry(tag.name, text))
                is Author,
                is Constructor,
                is CustomTagWrapper,
                is Property,
                is Receiver,
                is Sample,
                is Suppress,
                is Version -> Unit
            }
        }

        fun body(): String {
            val body = StringBuilder(description)
            deprecated?.let { body.append(BREAK).append("**Deprecated.** ").append(it) }
            section(body, "Throws", thrown)
            section(body, "See also", seen)
            since?.let { body.append(BREAK).append("**Since:** ").append(it) }
            return body.toString()
        }

        private fun entry(
            name: String,
            text: String,
        ) = "`$name`" + if (text.isEmpty()) "" else ": $text"

        private fun section(
            body: StringBuilder,
            title: String,
            lines: List<String>,
        ) {
            if (lines.isNotEmpty()) {
                body.append(BREAK).append("**").append(title).append("**\n")
                lines.forEach { body.append("\n- ").append(it) }
            }
        }
    }

    private fun tidy(text: String): String = MAX_BLANKS.replace(text.trim(), "\n\n")

    private fun isBlock(tag: DocTag): Boolean =
        tag is P ||
            tag is Ul ||
            tag is Ol ||
            tag is CodeBlock ||
            tag is BlockQuote ||
            tag is HorizontalRule ||
            tag is H1 ||
            tag is H2 ||
            tag is H3 ||
            tag is H4 ||
            tag is H5 ||
            tag is H6

    private fun blocks(children: List<DocTag>): String {
        val parts = ArrayList<String>()
        val inline = StringBuilder()
        for (child in children) {
            if (isBlock(child) || child is CustomDocTag) {
                if (inline.isNotBlank()) {
                    parts.add(inline.toString().trim())
                }
                inline.clear()
                val text = block(child)
                if (text.isNotBlank()) {
                    parts.add(text)
                }
            } else {
                inline.append(inline(child))
            }
        }
        if (inline.isNotBlank()) {
            parts.add(inline.toString().trim())
        }
        return parts.joinToString("\n\n")
    }

    private fun block(tag: DocTag): String =
        when {
            tag is Ul -> tag.children.joinToString("\n") { "- " + item(it) }

            tag is Ol ->
                tag.children
                    .mapIndexed { index, child -> "${index + 1}. " + item(child) }
                    .joinToString("\n")

            tag is CodeBlock -> "```\n" + raw(tag) + "\n```"

            tag is BlockQuote -> blocks(tag.children).lines().joinToString("\n") { "> $it" }

            tag is HorizontalRule -> "---"

            tag is H1 -> "# " + inlines(tag)

            tag is H2 -> "## " + inlines(tag)

            tag is H3 -> "### " + inlines(tag)

            tag is H4 -> "#### " + inlines(tag)

            tag is H5 -> "##### " + inlines(tag)

            tag is H6 -> "###### " + inlines(tag)

            tag is P -> inlines(tag).trim()

            else -> blocks(tag.children)
        }

    private fun item(tag: DocTag): String {
        val text = if (tag is Li) blocks(tag.children) else blocks(listOf(tag))
        return text
            .lines()
            .mapIndexed { index, line -> if (index == 0) line else "  $line" }
            .joinToString("\n")
    }

    private fun inlines(tag: DocTag): String = tag.children.joinToString("") { inline(it) }

    private fun inline(tag: DocTag): String =
        when {
            tag is Text -> Markdown.escape(tag.body)

            tag is B || tag is Strong -> "**" + inlines(tag) + "**"

            tag is I || tag is Em -> "*" + inlines(tag) + "*"

            tag is CodeInline -> "`" + raw(tag).replace("`", "") + "`"

            tag is Br -> "  \n"

            tag is DocumentationLink -> link(tag)

            tag is A ->
                tag.params["href"]?.let { "[" + inlines(tag).replace("]", "") + "]($it)" }
                    ?: inlines(tag)

            else -> if (isBlock(tag)) block(tag) else inlines(tag)
        }

    private fun link(tag: DocumentationLink): String {
        val label = inlines(tag).replace("[", "").replace("]", "")
        val target = Keys.linkTarget(tag.dri) ?: return "`" + raw(tag).replace("`", "") + "`"
        return "[$label](jvm:$target)"
    }

    private fun raw(tag: DocTag): String =
        if (tag is Text) tag.body else tag.children.joinToString("") { raw(it) }
}
