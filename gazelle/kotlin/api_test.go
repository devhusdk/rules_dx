package kotlin

import (
	"reflect"
	"testing"
)

func TestParseExposed(t *testing.T) {
	parsed := Parse([]byte(`package demo

import com.a.Alias as Renamed
import com.a.Plain
import com.a.Hidden
import com.a.Wild.*
import com.j.JsonProperty
import com.j.Named

class Box(val held: Plain, seed: Renamed, private val inner: Hidden, opt: Hidden = Hidden()) {
    private fun hidden(x: Hidden) {}
    internal fun shared(x: Hidden) {}
    protected val guarded: Hidden = make()
    fun get(n: Int): List<Plain>? = null
    val prop: com.b.Qualified = make()
    companion object {
        fun build(): Renamed = TODO()
    }
}

class Sealed private constructor(x: Hidden) { fun open(): Plain = TODO() }

private class Secret { fun leak(x: Hidden) {} }

internal object Local { fun leak(x: Hidden) {} }

fun top(x: Hidden) {}

class Dto(@JsonProperty("id") val id: String, @field:JsonProperty("n") val n: Plain)

class Svc { fun find(@Named("q") q: String): Plain = TODO() }
`))
	if parsed.PackageErr != nil || parsed.Package != "demo" {
		t.Errorf("package = %q, %v; want demo", parsed.Package, parsed.PackageErr)
	}
	want := map[string]map[string][]string{
		"demo.Box": {
			constructor: {"com.a.Alias", "com.a.Plain"},
			"held":      {"com.a.Plain"},
			"get":       {"com.a.Plain"},
			"prop":      {"com.b.Qualified"},
			"build":     {"com.a.Alias"},
		},
		"demo.Dto": {
			constructor: {"com.a.Plain"},
			"n":         {"com.a.Plain"},
		},
		"demo.Svc": {
			"find": {"com.a.Plain"},
		},
		"demo.Sealed": {
			"open": {"com.a.Plain"},
		},
	}
	if got := parsed.API.Exposed; !reflect.DeepEqual(got, want) {
		t.Errorf("Exposed = %v, want %v", got, want)
	}
}

func TestParseUses(t *testing.T) {
	got := Parse([]byte(`package demo

import a.Api
import a.Box
import a.Repo
import b.*

class Use(private val held: Box) {
    fun run(m: Map<String, String>, other: Box?) {
        Api.groups(Box(1))
        m.get("k")
        other?.size()
        this.held.peek()
        Wild.call()
        val r = Repo::load
        val made = Box(2)
        made.first()
        val list = listOf(1)
        list.first()
    }
}
`)).API.Uses
	want := map[string]map[string]bool{
		"a.Api":  {"groups": true},
		"a.Box":  {constructor: true, "size": true, "peek": true, "first": true},
		"a.Repo": {"load": true},
		"Wild":   {"call": true},
	}
	for class, members := range want {
		if !reflect.DeepEqual(got[class], members) {
			t.Errorf("Uses[%q] = %v, want %v", class, got[class], members)
		}
	}
	for _, class := range []string{"m", "list", "Repo"} {
		if got[class] != nil {
			t.Errorf("Uses[%q] = %v, want none", class, got[class])
		}
	}
}
