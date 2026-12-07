package dx.docs.dokka

internal object Markdown {
    private const val ESCAPE_SLACK = 8

    fun escape(text: String): String {
        val out = StringBuilder(text.length + ESCAPE_SLACK)
        for (ch in text) {
            when (ch) {
                '<' -> out.append("&lt;")

                '>' -> out.append("&gt;")

                '&' -> out.append("&amp;")

                '\\',
                '`',
                '*',
                '_',
                '[',
                ']' -> out.append('\\').append(ch)

                else -> out.append(ch)
            }
        }
        return out.toString()
    }
}
