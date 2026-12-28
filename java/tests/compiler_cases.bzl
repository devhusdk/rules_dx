"""The sources and options that the javac, kotlinc and scalac check tests expect a log for."""

load("//java/private/quality:strict_flags.bzl", "JAVAC_STRICT_FLAGS", "KOTLINC_STRICT_FLAGS")
load("//scala/private/toolchain:releases.bzl", "SCALA2_STRICT_FLAGS", "SCALA3_STRICT_FLAGS")
load(":check_log.bzl", "check_case")

visibility("private")

_JAVA_SOURCE = "public class J { public static int one() { return 1; } }\n"

_JAVAC_STRICT = ["javacopt=" + flag for flag in JAVAC_STRICT_FLAGS]

_JAVA_SORTED = {
    "source=A.java": "class A { void f() { aa(); } }\n",
    "source=Z.java": "class Z { void f() { zz(); } }\n",
}

_ERROR_PRONE_JARS = [
    "errorpronepath=$(execpath @dx_error_prone//jar)",
    "errorpronepath=$(execpath @dx_error_prone_dataflow//jar)",
]

_ERROR_PRONE_CONFIG = ["errorprone=$(execpath //core/quality/configs/errorprone:config.flags)"]

def _error_prone(files, javacopts, processors = []):
    options = ["javacopt=" + option for option in javacopts]
    return check_case(files, options + _ERROR_PRONE_JARS + processors + _ERROR_PRONE_CONFIG)

_JAVA_STYLE = {"source=style/Style.java": """\
package style;
final class Style {
  void f(boolean b) {
    if (b) return;
  }
}
"""}

_JAVA_MOCKED = {
    "source=org/junit/runner/RunWith.java": """\
package org.junit.runner;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
@Retention(RetentionPolicy.RUNTIME)
public @interface RunWith {
  Class<?> value();
}
""",
    "source=org/junit/runners/JUnit4.java": "package org.junit.runners;\npublic final class JUnit4 {}\n",
    "source=org/mockito/Mock.java": """\
package org.mockito;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
@Retention(RetentionPolicy.RUNTIME)
public @interface Mock {}
""",
    "source=org/mockito/Mockito.java": """\
package org.mockito;
import org.mockito.stubbing.OngoingStubbing;
public final class Mockito {
  private Mockito() {}
  public static <T> T mock(final Class<T> type) {
    throw new UnsupportedOperationException(type.getName());
  }
  public static <T> OngoingStubbing<T> when(final T call) {
    throw new UnsupportedOperationException(String.valueOf(call));
  }
}
""",
    "source=org/mockito/stubbing/OngoingStubbing.java": "package org.mockito.stubbing;\npublic interface OngoingStubbing<T> {}\n",
    "source=p/Mocked.java": """\
package p;
import org.mockito.Mock;
import org.junit.runner.RunWith;
import org.junit.runners.JUnit4;
import org.mockito.Mockito;
@RunWith(JUnit4.class)
final class Mocked {
  @Mock Sealed field;
  static final class Sealed {
    final int value() {
      return 1;
    }
  }
  Object stub() {
    final Sealed sealed = Mockito.mock(Sealed.class);
    return Mockito.when(sealed.value());
  }
}
""",
}

_JAVA_FINDINGS = _JAVA_STYLE | _JAVA_MOCKED | {
    "source=bug/Bug.java": "package bug;\nfinal class Bug {\n  void f() {\n    \"s\".trim();\n  }\n}\n",
    "source=dataflow/Nulls.java": """\
package dataflow;
final class Nulls {
  int f(boolean b) {
    return (b ? null : "s").length();
  }
  String g(boolean b) {
    String s = b ? null : "s";
    return s;
  }
}
""",
    "source=javax/inject/Inject.java": "package javax.inject;\npublic @interface Inject {}\n",
    "source=library/Injected.java": """\
package library;
import javax.inject.Inject;
final class Injected {
  @Inject
  public Injected() {}
}
""",
    "source=nullarg/NullArg.java": """\
package nullarg;
final class NullArg {
  Object f = java.util.Optional.of(null);
}
""",
}

JAVAC_CASES = {
    "clean": check_case({"source=A.java": "class A { int f() { return 1; } }\n"}),
    "error_prone_clean": _error_prone(
        {"source=p/Clean.java": "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n"},
        ["-Werror"],
        ["processorpath=$(execpath :old_guava)"],
    ),
    "error_prone_enabled": _error_prone(_JAVA_STYLE | _JAVA_MOCKED, [
        "-Xep:MissingBraces:ERROR",
        "-Xep:CannotMockFinalClass:WARN",
        "-Xep:CannotMockMethod:WARN",
    ]),
    "error_prone_findings": _error_prone(_JAVA_FINDINGS, ["-Werror"]),
    "error_prone_off": _error_prone(_JAVA_STYLE, ["-Xep:MissingBraces:OFF", "-Werror"]),
    "error_prone_release": _error_prone(
        {"source=p/Clean.java": "package p;\nfinal class Clean {\n  int f() {\n    return 1;\n  }\n}\n"},
        ["--release", "17"],
    ),
    "module": check_case({
        "source=app/Use.java": "package app;\nclass Use { String f() { return demo.text.Shout.of(\"a\"); } }\n",
        "source=module-info.java": "module app { requires demo.text; }\n",
    }, ["classpath=$(execpath //java/tests/fixtures/modules/text/src/main/java)"]),
    "processor_option": check_case({"source=F.java": "class F { int f() { return 1; } }\n"}, [
        "processorpath=$(execpath :option_processor)",
        "processor=p.Proc",
        "javacopt=-Ap.option=",
        "javacopt=-Xlint:all",
        "javacopt=-Werror",
    ]),
    "sorted": check_case(_JAVA_SORTED),
    "sorted_reversed": check_case({name: _JAVA_SORTED[name] for name in reversed(_JAVA_SORTED.keys())}),
    "source_target": check_case({"source=E.java": "class E { int f() { return 1; } }\n"}, [
        "javacopt=-source",
        "javacopt=17",
        "javacopt=-target",
        "javacopt=17",
    ]),
    "srcjar": check_case({}, ["srcjar=$(execpath :java_error_srcjar)"]),
    "srcjar_again": check_case({}, ["srcjar=$(execpath :java_error_srcjar)"]),
    "strict_clean": check_case({"source=Clean.java": "class Clean { int f() { return 1; } }\n"}, _JAVAC_STRICT),
    "strict_dirty": check_case({"source=Dirty.java": "import java.util.*;\nclass Dirty { List l = new ArrayList(); }\n"}, _JAVAC_STRICT),
    "tabs": check_case({"source=T.java": "class T {\n\t\tint f() { return \"s\"; }\n}\n"}),
    "type_error": check_case({"source=B.java": "class B {\n  int f() { return \"s\"; }\n}\n"}),
    "werror": check_case(
        {"source=C.java": "import java.util.*;\nclass C { List l = new ArrayList(); }\n"},
        ["javacopt=-Xlint:all", "javacopt=-Werror"],
    ),
}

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
        "warts=$(execpath //core/quality/configs/wartremover:plugin_3_6.txt)",
        "warts=$(execpath %s)" % extra,
    ]
    return {
        "wart_bug": check_case({"source=Dirty.scala": "object Bug { val x: String = null }\n"}, shipped),
        "wart_clean": check_case(_SCALA_CLEAN, shipped),
        "wart_style": check_case({"source=Dirty.scala": "object Style { var n: Int = 0 }\n"}, shipped),
    }

def wart_failure_cases(jar):
    """The check of a wart name that does not load, with the wartremover plugin jar."""
    return {
        "wart_bogus": check_case(
            _SCALA_CLEAN | {"warts=warts.txt": "NoSuchWart\n"},
            ["plugin=$(execpath %s)" % jar],
        ),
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

SCALA_JAR_SOURCES = {
    "missing": ["object Missing { def f(n: Int): Int = n }"],
    "scala2_macros": [
        "package macros",
        "import scala.language.experimental.macros",
        "import scala.reflect.macros.blackbox.Context",
        "object Hello {",
        "  def hello: String = macro impl",
        "  def impl(c: Context): c.Tree = { import c.universe._; Literal(Constant(\"hi\")) }",
        "}",
    ],
    "scala3_macros": [
        "package macros",
        "import scala.quoted.*",
        "object Hello:",
        "  inline def hello: String = ${ impl }",
        "  def impl(using Quotes): Expr[String] = Expr(\"hi\")",
    ],
    "used": ["object Used { def f(n: Int): Int = n }"],
}
