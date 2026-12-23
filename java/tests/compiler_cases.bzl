"""The sources and options that the kotlinc and scalac check tests expect a log for."""

load("//java/private/quality:strict_flags.bzl", "KOTLINC_STRICT_FLAGS", "SCALA2_STRICT_FLAGS", "SCALA3_STRICT_FLAGS")
load(":check_log.bzl", "check_case")

visibility("private")

_JAVA_SOURCE = "public class J { public static int one() { return 1; } }\n"

_KOTLIN_STRICT = ["kotlincopt=" + flag for flag in KOTLINC_STRICT_FLAGS]

KOTLINC_CASES = {
    "clean": check_case({"source=A.kt": "fun f(): Int = 1\n"}),
    "friend": check_case({"source=A.kt": "fun f(): Int = 1\n"}, ["module=lib", "friend=none.jar"]),
    "java_source": check_case({
        "source=J.java": _JAVA_SOURCE,
        "source=K.kt": "fun f(): Int = J.one()\n",
    }),
    "strict_clean": check_case({"source=Clean.kt": "fun f(): Int = 1\n"}, _KOTLIN_STRICT),
    "strict_dirty": check_case({"source=Dirty.kt": "fun f(): Int {\n    val unused = 1\n    return 2\n}\n"}, _KOTLIN_STRICT),
    "type_error": check_case({"source=B.kt": "fun f(): Int {\n\treturn \"s\"\n}\n"}),
    "werror": check_case({"source=C.kt": "fun f(): Int { val a = 1 as Int; return a }\n"}, ["kotlincopt=-Werror"]),
}

_SCALA_CLEAN = {"source=Clean.scala": "object Clean { def f: Int = 1 }\n"}

_SCALA_SRCJAR = check_case({}, ["srcjar=$(execpath :scala_error_srcjar)"])

_SCALA_JAVA_SOURCE = check_case({
    "source=J.java": _JAVA_SOURCE,
    "source=S.scala": "object S { def f: Int = J.one() }\n",
})

_SCALA_TYPE_ERROR = check_case({"source=B.scala": "object B {\n\tval s = \"😀\"; val n: Int = \"s\"\n}\n"})

def _strict(flags, dirty, deprecated, feature):
    options = ["scalacopt=" + flag for flag in flags]
    return {
        "strict_clean": check_case(_SCALA_CLEAN, options),
        "strict_deprecated": check_case({"source=D.scala": deprecated}, options),
        "strict_dirty": check_case({"source=Dirty.scala": dirty}, options),
        "strict_feature": check_case({"source=F.scala": feature}, options),
    }

def _warts(jar, extra):
    shipped = [
        "plugin=$(execpath %s)" % jar,
        "warts=$(execpath //core/quality/configs/wartremover:config.txt)",
        "warts=$(execpath %s)" % extra,
    ]
    return {
        "wart_bug": check_case({"source=Dirty.scala": "object Bug { val x: String = null }\n"}, shipped),
        "wart_clean": check_case(_SCALA_CLEAN, shipped),
        "wart_style": check_case({"source=Dirty.scala": "object Style { var n: Int = 0 }\n"}, shipped),
    }

def _guards(sources, flags):
    return {
        "guard_" + name.lower(): check_case({"source=%s.scala" % name: source}, ["scalacopt=" + flag for flag in flags])
        for name, source in sources.items()
    }

_SCALA2_DEPRECATED = "object D {\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n}\n"

_SCALA2_UNUSED = {"source=U.scala": """\
import scala.collection.mutable
object U {
  private val n: Int = 1
  def f: Int = 2
}
"""}

SCALA2_CASES = {
    "clean": check_case({"source=A.scala": "object A { def f: Int = 1 }\n"}),
    "deprecation": check_case({"source=D.scala": _SCALA2_DEPRECATED}, ["scalacopt=-deprecation"]),
    "java_source": _SCALA_JAVA_SOURCE,
    "srcjar": _SCALA_SRCJAR,
    "type_error": _SCALA_TYPE_ERROR,
    "unused": check_case(_SCALA2_UNUSED, ["scalacopt=-Wunused:_"]),
    "unused_info": check_case(_SCALA2_UNUSED, [
        "scalacopt=-Wunused:_",
        "scalacopt=-Wconf:cat=unused:info",
        "scalacopt=-Wconf:cat=unused:w",
    ]),
    "werror": check_case({"source=D.scala": _SCALA2_DEPRECATED}, ["scalacopt=-deprecation", "scalacopt=-Werror"]),
} | _strict(
    SCALA2_STRICT_FLAGS,
    dirty = "object Dirty { def f(o: AnyRef): String = s\"$o\" }\n",
    deprecated = _SCALA2_DEPRECATED,
    feature = "object F { implicit def asText(n: Int): String = n.toString }\n",
) | _warts("@dx_wartremover_2_13_18//jar", "//core/quality/configs/wartremover:scala2.txt") | _guards({
    "Discard": """\
import scala.concurrent.Future
object Discard {
  def f: Future[Int] = Future.successful(1)
  def g: Unit = f
}
""",
    "Interpolator": "object Interpolator {\n  val n: Int = 1\n  def g: String = \"n is $n\"\n}\n",
    "NonLocal": """\
object NonLocal {
  def g(xs: List[Int]): Int = {
    xs.foreach { x => if (x > 0) return x }
    0
  }
}
""",
    "Statement": """\
import scala.concurrent.Future
object Statement {
  def f: Future[Int] = Future.successful(1)
  def g: Int = { f; 2 }
}
""",
}, [
    "-Wvalue-discard",
    "-Wnonunit-statement",
    "-Xlint:missing-interpolator,nonlocal-return",
    "-Werror",
])

_SCALA3_DEPRECATED = "object D:\n  @deprecated(\"no\", \"1\") def old: Int = 1\n  def g: Int = old\n"

SCALA3_CASES = {
    "bad_option": check_case({"source=A.scala": "object A:\n  def f: Int = 1\n"}, ["scalacopt=-source:nonsense"]),
    "clean": check_case({"source=A.scala": "object A:\n  def f: Int = 1\n"}),
    "deprecation": check_case({"source=D.scala": _SCALA3_DEPRECATED}, ["scalacopt=-deprecation"]),
    "java_source": _SCALA_JAVA_SOURCE,
    "srcjar": _SCALA_SRCJAR,
    "type_error": _SCALA_TYPE_ERROR,
    "unused": check_case({"source=U.scala": """\
import scala.collection.mutable
object U:
  private val n: Int = 1
  def f: Int = 2
"""}, ["scalacopt=-Wunused:all"]),
    "werror": check_case({"source=D.scala": _SCALA3_DEPRECATED}, ["scalacopt=-deprecation", "scalacopt=-Werror"]),
} | _strict(
    SCALA3_STRICT_FLAGS,
    dirty = "import scala.collection.mutable\nobject Dirty { def f: Int = 1 }\n",
    deprecated = _SCALA3_DEPRECATED,
    feature = "object F:\n  implicit def asText(n: Int): String = n.toString\n",
) | _warts("@dx_wartremover_3_3_9//jar", "//core/quality/configs/wartremover:scala3.txt") | _guards({
    "Discard": """\
import scala.concurrent.Future
object Discard:
  def f: Future[Int] = Future.successful(1)
  def g: Unit = f
""",
    "Statement": """\
import scala.concurrent.Future
object Statement:
  def f: Future[Int] = Future.successful(1)
  def g: Int =
    f
    2
""",
}, [
    "-Wvalue-discard",
    "-Wnonunit-statement",
    "-Werror",
])
