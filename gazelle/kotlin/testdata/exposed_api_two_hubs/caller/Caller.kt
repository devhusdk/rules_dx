package acme.caller

import acme.lib.Api

class Caller {
    fun run() = Api.groups(listOf("a"))
}
