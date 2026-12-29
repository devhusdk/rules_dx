package acme.lib

import com.thirdparty.Multimap
import com.thirdparty.Secret

object Repo {
    fun name(): String = "repo"

    fun get(key: String): Multimap<String, String> = TODO()

    internal fun peek(): Secret = TODO()
}
