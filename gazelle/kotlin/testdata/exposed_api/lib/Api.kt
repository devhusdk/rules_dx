package acme.lib

import com.thirdparty.Multimap

object Api {
    fun name(): String = "api"

    fun groups(names: List<String>): Multimap<Char, String> = TODO()
}
