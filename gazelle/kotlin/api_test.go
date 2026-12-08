package kotlin

import (
	"reflect"
	"testing"
)

func TestExposedTypes(t *testing.T) {
	got := ExposedTypes([]byte(`package demo

import com.a.Alias as Renamed
import com.a.Plain
import com.a.Hidden
import com.a.Wild.*

class Box(val held: Plain, seed: Renamed) {
    private fun hidden(x: Hidden) {}
    fun get(n: Int): List<Plain>? = null
    val prop: com.b.Qualified = make()
    companion object {
        fun build(): Renamed = TODO()
    }
}

private class Secret { fun leak(x: Hidden) {} }

fun top(x: Hidden) {}
`))
	want := map[string]map[string][]string{
		"demo.Box": {
			"Box":   {"com.a.Alias", "com.a.Plain"},
			"held":  {"com.a.Plain"},
			"get":   {"com.a.Plain"},
			"prop":  {"com.b.Qualified"},
			"build": {"com.a.Alias"},
		},
	}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("ExposedTypes = %v, want %v", got, want)
	}
}

func TestUsedNames(t *testing.T) {
	got := UsedNames([]byte("package demo\n\nclass Use { fun run() = Api.groups(Box(1)) }\n"))
	for _, name := range []string{"Api", "groups", "Box", "run"} {
		if !got[name] {
			t.Errorf("UsedNames missed %q in %v", name, got)
		}
	}
}
