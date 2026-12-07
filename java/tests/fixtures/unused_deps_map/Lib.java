package fixtures.unused_deps_map;

public final class Lib {
    private Lib() {}

    public static int value() {
        return Dep.value();
    }
}
