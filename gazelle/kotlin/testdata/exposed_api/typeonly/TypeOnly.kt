package acme.typeonly

import acme.lib.Client

class TypeOnly(val client: Client?) {
    fun describe(): String = "Client"
}
