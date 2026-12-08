package acme.collision

import acme.lib.Repo

class Collision {
    fun lookup(map: Map<String, String>): String? = map.get("k") ?: Repo.name()
}
