use super::{allow_all, warnings_as_errors};
use dx_bep::FailedAction;
use dx_families::{AllowValue, AllowWarnings, warning_rows};
use regex::Regex;
use std::collections::BTreeMap;

const FLAGS: &[(&str, &str, &str, &str)] = &[
    (
        "CppCompile",
        "cc_library",
        "zz_hints/a.cc:3:5: error: 'DX_MISSING' is not defined, evaluates to 0 [-Werror,-Wundef]
    3 | #if DX_MISSING
      |     ^
zz_hints/a.cc:7:12: error: use of old-style cast [-Werror,-Wold-style-cast]
    7 |     return (int)n;
      |            ^    ~
zz_hints/a.cc:6:9: error: unused variable 'unused' [-Werror,-Wunused-variable]
    6 |     int unused = 0;
      |         ^~~~~~
3 errors generated.",
        r#"cxxopts = ["-Wno-old-style-cast", "-Wno-undef", "-Wno-unused-variable"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "zz_hints/ctl/c.c: In function ‘dx_a’:
zz_hints/ctl/c.c:4:5: error: ‘DX_MISSING’ is not defined, evaluates to ‘0’ [-Werror=undef]
    4 | #if DX_MISSING
      |     ^~~~~~~~~~
cc1: all warnings being treated as errors",
        r#"conlyopts = ["-Wno-undef"]"#,
    ),
    (
        "GoCompilePkg",
        "go_library",
        "zz_hints/b.go:4:5: error: 'ZZ' is not defined, evaluates to 0 [-Werror,-Wundef]
    4 | #if ZZ
      |     ^
1 error generated.
compilepkg: error running subcommand external/+go+main___download_0_linux_amd64/pkg/tool/linux_amd64/cgo: exit status 2",
        r#"copts = ["-Wno-undef"]"#,
    ),
    (
        "Rustc",
        "rust_library",
        "error: unused import: `std::fmt`
 --> zz_hints/a.rs:1:5
  |
1 | use std::fmt;
  |     ^^^^^^^^
  |
  = note: `-D unused-imports` implied by `-D warnings`
  = help: to override `-D warnings` add `#[allow(unused_imports)]`

error: unused variable: `unused`
 --> zz_hints/a.rs:2:18
  |
2 | pub fn a() { let unused = 1; }
  |                  ^^^^^^ help: if this is intentional, prefix it with an underscore: `_unused`
  |
  = note: `-D unused-variables` implied by `-D warnings`
  = help: to override `-D warnings` add `#[allow(unused_variables)]`

error: aborting due to 2 previous errors",
        r#"rustc_flags = ["-Aunused-imports", "-Aunused-variables"]"#,
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/Prone.java:4: error: [JavaUtilDate] Date has a bad API that leads to bugs; prefer java.time.Instant or LocalDate.
    static long f() { return new Date().getTime(); }
                                               ^
    (see https://errorprone.info/bugpattern/JavaUtilDate)
zz_hints/Prone.java:4: error: [JavaUtilDate] Date has a bad API that leads to bugs; prefer java.time.Instant or LocalDate.
    static long f() { return new Date().getTime(); }
                             ^
    (see https://errorprone.info/bugpattern/JavaUtilDate)
zz_hints/Prone.java:5: error: [EmptyCatch] Caught exceptions should not be ignored
    static void g(Runnable r) { try { r.run(); } catch (RuntimeException e) { } }
                                                 ^
    (see https://google.github.io/styleguide/javaguide.html#s6.2-caught-exceptions)",
        r#"javacopts = ["-Xep:EmptyCatch:OFF", "-Xep:JavaUtilDate:OFF"]"#,
    ),
    (
        "Javac",
        "scala_library",
        "zz_hints/Lint.java:4: error: [rawtypes] found raw type: List
    static int f(List<String> x) { List raw = x; return raw.size(); }
                                   ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
zz_hints/Lint.java:5: error: [unchecked] unchecked cast
    static int g(Object o) { return ((List<String>) o).size(); }
                                                    ^
  required: List<String>
  found:    Object
zz_hints/Lint.java:6: error: [removal] Integer(int) in Integer has been deprecated and marked for removal
    static Integer h() { return new Integer(3); }
                                ^
error: warnings found and -Werror specified",
        r#"javacopts = ["-Xlint:-rawtypes", "-Xlint:-removal", "-Xlint:-unchecked"]"#,
    ),
    (
        "Scalac",
        "scala_library",
        "zz_hints/a.scala:2: warning: Unused import
import scala.collection.mutable
                        ^
zz_hints/a.scala:5: warning: method old in object A is deprecated (since 1): x
  def f(): Int = old()
                 ^
zz_hints/a.scala:6: warning: match may not be exhaustive.
It would fail on the following input: None
  def g(x: Option[Int]): Int = x match { case Some(n) => n }
                               ^
error: No warnings can be incurred under -Werror.
3 warnings
1 error
Build failure with errors.",
        r#"scalacopts = ["-Wconf:cat=deprecation:s", "-Wconf:cat=other-match-analysis:s", "-Wconf:cat=unused-imports:s"]"#,
    ),
    (
        "Scalac",
        "scala_library",
        "-- Error: zz_hints/ctl/s2.scala:5:17 -------------------------------------------
5 |  def f(): Int = old()
  |                 ^^^
  |                 method old in object Old is deprecated since 1: x
1 error found
Build failure with errors.",
        r#"scalacopts = ["-Wconf:cat=deprecation:s"]"#,
    ),
    (
        "HaskellBuildLibrary",
        "_haskell_library",
        "zz_hints/A.hs:2:1: error: [GHC-66111] [-Wunused-imports, Werror=unused-imports]
    The import of `Data.List' is redundant
      except perhaps to import instances from `Data.List'
    To import instances alone, use: import Data.List()
  |
2 | import Data.List
  | ^^^^^^^^^^^^^^^^

zz_hints/A.hs:4:11: error: [GHC-40910] [-Wunused-local-binds, Werror=unused-local-binds]
    Defined but not used: `y'
  |
4 | f x = let y = 1 in x
  |           ^

zz_hints/A.hs:4:15: error: [GHC-18042] [-Wtype-defaults, Werror=type-defaults]
    * Defaulting the type variable `a0' to type `Integer' in the following constraint
        Num a0 arising from the literal `1'
    * In the expression: 1
      In an equation for `y': y = 1
      In the expression: let y = 1 in x
  |
4 | f x = let y = 1 in x
  |               ^",
        r#"ghcopts = ["-Wno-type-defaults", "-Wno-unused-imports", "-Wno-unused-local-binds"]"#,
    ),
    (
        "CompileOCamlModule",
        "ocaml_module",
        r#"File "zz_hints/a.ml", line 1, characters 0-9:
1 | open List
    ^^^^^^^^^
Error (warning 33 [unused-open]): unused open Stdlib.List.

File "zz_hints/a.ml", line 2, characters 6-12:
2 | let f unused = 1
          ^^^^^^
Error (warning 27 [unused-var-strict]): unused variable unused."#,
        r#"opts = ["-w=-27", "-w=-33"]"#,
    ),
    (
        "ERLC",
        "_erlang_bytecode",
        "compile: warnings being treated as errors
a.erl:3:1: missing specification for function f/1
a.erl:3:3: variable 'X' is unused
a.erl:3:9: variable 'Y' is unused
a.erl:4:1: function g/0 is unused",
        r#"erlc_opts = ["+nowarn_missing_spec", "+nowarn_unused_function", "+nowarn_unused_vars"]"#,
    ),
    (
        "ELIXIRC",
        "elixir_bytecode",
        "    warning: Missing.call/0 is undefined (module Missing is not available or is yet to be defined). Make sure the module name is correct and has been specified in full (or that an alias has been defined)
    │
  4 │   def g, do: Missing.call()
    │                      ~
    │
    └─ ex.ex:4:22: ZzEx.g/0

Compilation failed due to warnings while using the --warnings-as-errors option",
        r#"no_warn_undefined = ["Missing"]"#,
    ),
    (
        "FortranCompile",
        "fortran_library",
        "error: Semantic errors in zz_hints/a.f90
zz_hints/a.f90:6:13: warning: Value of local variable 'y' is never used [-Wunused-variable]
      real :: y
              ^",
        r#"copts = ["-Wno-unused-variable"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "In file included from zz_hints/m.cc:1:
./zz_hints/cast.h: In function ‘int dx_cast(double)’:
./zz_hints/cast.h:2:44: error: use of old-style cast to ‘int’ [-Werror=old-style-cast]
    2 | inline int dx_cast(double x) { return (int)x; }
      |                                            ^
      |                                       ------
      |                                       static_cast<int> (x)
zz_hints/m.cc: In function ‘int dx_cc(double)’:
zz_hints/m.cc:3:48: error: use of old-style cast to ‘int’ [-Werror=old-style-cast]
    3 | int dx_cc(double x) { return dx_cast(x) + (int)x; }
      |                                                ^
      |                                           ------
      |                                           static_cast<int> (x)
cc1plus: all warnings being treated as errors",
        r#"cxxopts = ["-Wno-old-style-cast"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "zz_hints/m.c:1:9: error: a function declaration without a prototype is deprecated in all versions of C [-Werror,-Wstrict-prototypes]
    1 | int dx_c();
      |         ^
      |          void
zz_hints/m.c:2:9: error: a function declaration without a prototype is deprecated in all versions of C [-Werror,-Wstrict-prototypes]
    2 | int dx_c() { return 1; }
      |         ^
      |          void
zz_hints/m.c:2:5: error: no previous prototype for function 'dx_c' [-Werror,-Wmissing-prototypes]
    2 | int dx_c() { return 1; }
      |     ^
zz_hints/m.c:1:5: note: this declaration is not a prototype; add 'void' to make it a prototype for a zero-parameter function
    1 | int dx_c();
      |     ^
      |          void
3 errors generated.",
        r#"conlyopts = ["-Wno-missing-prototypes", "-Wno-strict-prototypes"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "zz_hints/cast.h:2:39: error: use of old-style cast [-Werror,-Wold-style-cast]
    2 | inline int dx_cast(double x) { return (int)x; }
      |                                       ^    ~
1 error generated.",
        r#"cxxopts = ["-Wno-old-style-cast"]"#,
    ),
    (
        "GoCompilePkg",
        "go_library",
        "zz_hints/x.cc:2:5: error: 'ZZ' is not defined, evaluates to 0 [-Werror,-Wundef]
    2 | #if ZZ
      |     ^
1 error generated.",
        r#"cxxopts = ["-Wno-undef"]"#,
    ),
    (
        "Scalac",
        "scala_library",
        "zz_hints/s.scala:2: warning: Unused import
import scala.collection.mutable
                        ^
zz_hints/s.scala:6: warning: match may not be exhaustive.
It would fail on the following input: None
  def g(x: Option[Int]): Int = x match { case Some(n) => n }
                               ^
zz_hints/s.scala:5: warning: method old in object A is deprecated (since 1): x
  def f(): Int = old()
                 ^
error: No warnings can be incurred under -Xfatal-warnings.
three warnings found
one error found
Build failure with errors.",
        r#"scalacopts = ["-Wconf:cat=deprecation:s", "-Wconf:cat=other-match-analysis:s", "-Wconf:cat=unused-imports:s"]"#,
    ),
    (
        "Scalac",
        "scala_library",
        "-- Deprecation Warning: zz_hints/s.scala:5:17 ----------------------------------
5 |  def f(): Int = old()
  |                 ^^^
  |                 method old in object A is deprecated since 1: x
-- [E029] Pattern Match Exhaustivity Warning: zz_hints/s.scala:6:31 ------------
6 |  def g(x: Option[Int]): Int = x match { case Some(n) => n }
  |                               ^
  |                               match may not be exhaustive.
  |
  |                               It would fail on pattern case: None
  |
  | longer explanation available when compiling with `-explain`
-- [E198] Unused Symbol Warning: zz_hints/s.scala:2:24 -------------------------
2 |import scala.collection.mutable
  |                        ^^^^^^^
  |                        unused import
No warnings can be incurred under -Werror
3 warnings found
1 error found
Build failure with errors.",
        r#"scalacopts = ["-Wconf:cat=deprecation:s", "-Wconf:id=E029:s", "-Wconf:id=E198:s"]"#,
    ),
    (
        "FortranCompile",
        "fortran_library",
        "error: Semantic errors in zz_hints/port.f90
zz_hints/port.f90:7:5: portability: A DO loop should terminate with an END DO or CONTINUE [-Wold-label-do-end-statements]
      do 10 i = 1, 3
      ^^^^^^^^^^^^^^
zz_hints/port.f90:8:1: DO loop currently ends at statement:
  10    n = n + i
  ^^^^^^^^^^^^^^^",
        r#"copts = ["-Wno-old-label-do-end-statements"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "In file included from zz_hints/t.cc:2:
./zz_hints/impl.c:1:36: error: use of old-style cast [-Werror,-Wold-style-cast]
    1 | static int dx_i(double x) { return (int)x; }
      |                                    ^    ~
1 error generated.",
        r#"cxxopts = ["-Wno-old-style-cast"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "In file included from zz_hints/nested.h:1,
                 from zz_hints/n.cc:1:
zz_hints/impl.c: In function ‘int dx_i(double)’:
zz_hints/impl.c:1:41: error: use of old-style cast to ‘int’ [-Werror=old-style-cast]
    1 | static int dx_i(double x) { return (int)x; }
      |                                         ^
      |                                    ------
      |                                    static_cast<int> (x)
cc1plus: all warnings being treated as errors",
        r#"cxxopts = ["-Wno-old-style-cast"]"#,
    ),
    (
        "CppCompile",
        "cc_library",
        "error: unknown warning option '-Wno-dx-nope' [-Werror,-Wunknown-warning-option]
error: unknown warning option '-Wno-dx-nope' [-Werror,-Wunknown-warning-option]
2 errors generated.",
        r#"copts = ["-Wno-unknown-warning-option"]"#,
    ),
    (
        "RustcMetadata",
        "rust_library",
        "error: unused import: `std::fmt`
 --> zz_hints/r.rs:1:5
  |
1 | use std::fmt;
  |     ^^^^^^^^
  |
  = note: `-D unused-imports` implied by `-D warnings`
  = help: to override `-D warnings` add `#[allow(unused_imports)]`

error: aborting due to 1 previous error",
        r#"rustc_flags = ["-Aunused-imports"]"#,
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/J.java:3: error: [rawtypes] found raw type: List
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                         ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
zz_hints/J.java:3: error: cannot find symbol
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                                              ^
  symbol:   variable missing
  location: class J",
        r#"javacopts = ["-Xlint:-rawtypes"]"#,
    ),
    (
        "CompileOcamlSignature",
        "ocaml_signature",
        "File \"zz_hints/m.mli\", line 1, characters 0-9:
1 | open List
    ^^^^^^^^^
Error (warning 33 [unused-open]): unused open Stdlib.List.",
        r#"opts = ["-w=-33"]"#,
    ),
    (
        "CompileOCamlModule",
        "ocaml_module",
        "File \"zz_hints/alert3.ml\", line 9, characters 10-15:
9 | let g y = M.old y
              ^^^^^
Error (alert deprecated): M.old
no

File \"zz_hints/alert3.ml\", line 1, characters 0-9:
1 | open List
    ^^^^^^^^^
Error (warning 33 [unused-open]): unused open Stdlib.List.",
        r#"opts = ["-alert=-deprecated", "-w=-33"]"#,
    ),
    (
        "HaskellBuildLibraryProf",
        "_haskell_library",
        "zz_hints/HsA.hs:3:1: error: [GHC-66111] [-Wunused-imports, Werror=unused-imports]
    The import of `Data.List' is redundant
      except perhaps to import instances from `Data.List'
    To import instances alone, use: import Data.List()
  |
3 | import Data.List
  | ^^^^^^^^^^^^^^^^",
        r#"ghcopts = ["-Wno-unused-imports"]"#,
    ),
    (
        "Javac",
        "java_library",
        "error: [options] source value 8 is obsolete and will be removed in a future release
error: [options] target value 8 is obsolete and will be removed in a future release
error: [options] To suppress warnings about obsolete options, use -Xlint:-options.
bazel-out/cfg/bin/java/private/toolchain/platformclasspath_current.jar(/java/io/Console.class): error: [classfile] PermittedSubclasses attribute introduced in version 59.0 class files is ignored in version 53.0 class files
error: warnings found and -Werror specified",
        r#"javacopts = ["-Xlint:-classfile", "-Xlint:-options"]"#,
    ),
    (
        "Rustdoc",
        "rust_doc",
        "error: unresolved link to `Missing`
 --> zz_hints/clip.rs:1:9
  |
1 | //! A [`Missing`] doc.
  |         ^^^^^^^ no item named `Missing` in scope
  |
  = help: to escape `[` and `]` characters, add '\\' before them like `\\[` or `\\]`
  = note: `-D rustdoc::broken-intra-doc-links` implied by `-D warnings`
  = help: to override `-D warnings` add `#[allow(rustdoc::broken_intra_doc_links)]`

error: aborting due to 1 previous error",
        r#"rustdoc_flags = ["-Arustdoc::broken-intra-doc-links"]"#,
    ),
    (
        "FortranModules",
        "fortran_library",
        "error: Semantic errors in zz_hints/fa.f90
zz_hints/fa.f90:8:9: warning: INTEGER(4) division by zero [-Wfolding-exception]
      n = 1 / 0
          ^^^^^",
        r#"copts = ["-Wno-folding-exception"]"#,
    ),
    (
        "CppDepsScanning",
        "cc_library",
        "zz_hints/zz.cppm:2:5: error: ‘DX_MISSING’ is not defined, evaluates to ‘0’ [-Werror=undef]
    2 | #if DX_MISSING
      |     ^~~~~~~~~~
cc1plus: all warnings being treated as errors",
        r#"copts = ["-Wno-undef"]"#,
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/Multi.java:3: error: [FormatString] missing argument for format specifier '%s'
	static String f(int a) { return String.format(\"%s %s\", a); }
	                                             ^
    (see https://errorprone.info/bugpattern/FormatString)
zz_hints/Multi.java:4: error: [ReturnValueIgnored] Return value of 'trim' must be used
    static void g(String s) { s.trim(); new java.util.ArrayList<String>().add(1, s); s.replace('a', 'b'); }
                                    ^
    (see https://errorprone.info/bugpattern/ReturnValueIgnored)
  Did you mean 'static void g(String s) { s = s.trim(); new java.util.ArrayList<String>().add(1, s); s.replace('a', 'b'); }' or 'static void g(String s) {  new java.util.ArrayList<String>().add(1, s); s.replace('a', 'b'); }'?
zz_hints/Multi.java:4: error: [ReturnValueIgnored] Return value of 'replace' must be used
    static void g(String s) { s.trim(); new java.util.ArrayList<String>().add(1, s); s.replace('a', 'b'); }
                                                                                              ^
    (see https://errorprone.info/bugpattern/ReturnValueIgnored)
  Did you mean 'static void g(String s) { s.trim(); new java.util.ArrayList<String>().add(1, s); s = s.replace('a', 'b'); }' or 'static void g(String s) { s.trim(); new java.util.ArrayList<String>().add(1, s);  }'?",
        r#"javacopts = ["-Xep:FormatString:OFF", "-Xep:ReturnValueIgnored:OFF"]"#,
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/Obs.java:5: error: [JdkObsolete] Vector performs synchronization that is usually unnecessary; prefer ArrayList.
class Obs extends Vector<String> {
^
    (see https://errorprone.info/bugpattern/JdkObsolete)",
        r#"javacopts = ["-Xep:JdkObsolete:OFF"]"#,
    ),
];

const ADVICE: &[(&str, &str, &str)] = &[
    (
        "KotlinCompile",
        "kt_jvm_library",
        "error: warnings found and -Werror specified
zz_hints/a.kt:4:11: warning: 'fun old(): Int' is deprecated. no.
fun g() = old()
          ^^^
Dec 31, 2026 1:24:55 AM worker request 0
SEVERE: Compilation failure: compile phase failed:
error: warnings found and -Werror specified
zz_hints/a.kt:4:11: warning: 'fun old(): Int' is deprecated. no.
fun g() = old()
          ^^^",
    ),
    (
        "KotlinKapt",
        "kt_jvm_library",
        "warning: No SupportedSourceVersion annotation on Processor, returning RELEASE_6.
error: warnings found and -Werror specified",
    ),
    (
        "Javac",
        "kt_jvm_library",
        "zz_hints/ctl/Lint.java:11: error: [rawtypes] found raw type: List
    List raw = values;
    ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
error: warnings found and -Werror specified",
    ),
    (
        "CudaCompile",
        "cuda_library",
        r#"zz_hints/a.cu(2): error #177-D: variable "unused" was declared but never referenced
  __attribute__((global)) void k(int* p) { int unused; p[0] = 1; }
                                               ^

Remark: The warnings can be suppressed with "-diag-suppress <warning-number>"

zz_hints/a.cu(3): error #177-D: variable "u2" was declared but never referenced
  int dx_cu(int n) { int u2; return 1; }
                         ^

2 errors detected in the compilation of "zz_hints/a.cu"."#,
    ),
    (
        "CudaCompile",
        "cuda_library",
        "zz_hints/host.cu:2:37: error: implicit conversion loses integer precision: 'unsigned long' to 'int' [-Werror,-Wshorten-64-to-32]
    2 | int dx_h(unsigned long n) { int x = n; return x; } 
      |                                 ~   ^
1 error generated.",
    ),
    (
        "SwiftCompile",
        "swift_library",
        "zz_hints/a.swift:2:19: error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]\n1 | @available(*, deprecated) public func old() {}\n2 | public func f() { old(); let unused = 1 }\n  |                   `- error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]\n3 | \n\nzz_hints/a.swift:2:30: error: initialization of immutable value 'unused' was never used; consider replacing with assignment to '_' or removing it [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/no-usage\u{1b}\\NoUsage\u{1b}]8;;\u{1b}\\]\n1 | @available(*, deprecated) public func old() {}\n2 | public func f() { old(); let unused = 1 }\n  |                              `- error: initialization of immutable value 'unused' was never used; consider replacing with assignment to '_' or removing it [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/no-usage\u{1b}\\NoUsage\u{1b}]8;;\u{1b}\\]\n3 | \n\n[#DeprecatedDeclaration]: <https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration>\n[#NoUsage]: <https://docs.swift.org/compiler/documentation/diagnostics/no-usage>",
    ),
    (
        "CppCompile",
        "cc_library",
        "cc1: error: command-line option ‘-Wno-old-style-cast’ is valid for C++/ObjC++ but not for C [-Werror]
cc1: all warnings being treated as errors",
    ),
    (
        "FortranCompile",
        "fortran_library",
        "error: Could not parse a.f90
a.f90:7:10: portability: deprecated usage
  5 format(3Habc)
           ^
a.f90:7:3: in the context: FORMAT statement",
    ),
    (
        "SwiftCompile",
        "swift_library",
        "zz_hints/sw.swift:2:19: error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
1 | @available(*, deprecated) public func old() {}
2 | public func f() { old() }
  |                   `- error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
3 | public func h() -> Int { \"x\" }
4 |

zz_hints/sw.swift:3:26: error: cannot convert return expression of type 'String' to return type 'Int'
1 | @available(*, deprecated) public func old() {}
2 | public func f() { old() }
3 | public func h() -> Int { \"x\" }
  |                          `- error: cannot convert return expression of type 'String' to return type 'Int'
4 |

[#DeprecatedDeclaration]: <https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration>",
    ),
    (
        "Javac",
        "kt_jvm_library",
        "zz_hints/J.java:3: error: [rawtypes] found raw type: List
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                         ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
zz_hints/J.java:3: error: cannot find symbol
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                                              ^
  symbol:   variable missing
  location: class J",
    ),
    (
        "SwiftDeriveFiles",
        "swift_library",
        "zz_hints/sw.swift:2:19: error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
1 | @available(*, deprecated) public func old() {}
2 | public func f() { old() }
  |                   `- error: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
3 | 

[#DeprecatedDeclaration]: <https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration>",
    ),
    (
        "GoCompilePkg",
        "go_library",
        "zz_hints/c.go:3:37: error: ignored asm label 'foo' on automatic variable [-Werror]
    3 |  static int f(void) { int x __asm__(\"foo\") = 1; return x; }
      |                                     ^
1 error generated.
compilepkg: error running subcommand external/llvm++llvm_toolchain_minimal+llvm-toolchain-minimal-linux-amd64/bin/clang: exit status 1",
    ),
    (
        "HaskellBuildLibrary",
        "_haskell_library",
        "zz_hints/HsB.hs:3:10: error: [GHC-10107] [-Werror]
    * UNPACK pragma lacks '!' on the first argument of `T'
    * In the definition of data constructor `T'
      In the data type declaration for `T'
  |
3 | data T = T {-# UNPACK #-} Int
  |          ^^^^^^^^^^^^^^^^^^^^

zz_hints/HsB.hs:7:1: error: [GHC-35827] [-Werror]
    SPECIALISE pragma for non-overloaded function `f'
  |
7 | {-# SPECIALISE f :: Int -> Int #-}
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^",
    ),
];

const PARTLY: &[(&str, &str, &str, &str)] = &[
    (
        "ELIXIRC",
        "elixir_bytecode",
        r#"    warning: variable "unused" is unused (if the variable is not meant to be used, prefix it with an underscore)
    │
  6 │     unused = 1
    │     ~~~~~~
    │
    └─ zz_hints/ex.ex:6:5: ZzEx.h/0

    warning: Missing.call/0 is undefined (module Missing is not available or is yet to be defined). Make sure the module name is correct and has been specified in full (or that an alias has been defined)
    │
  3 │   def g, do: Missing.call()
    │                      ~
    │
    └─ ex.ex:3:22: ZzEx.g/0

Compilation failed due to warnings while using the --warnings-as-errors option"#,
        r#"no_warn_undefined = ["Missing"]"#,
    ),
    (
        "ERLC",
        "_erlang_bytecode",
        r#"compile: warnings being treated as errors
e.erl:3:1: missing specification for function f/1
e.erl:3:3: variable 'X' is unused
e.erl:3:9: variable 'Y' is unused
e.erl:5:1: function h/0 is unused
e.erl:5:12: erlang:now/0 is deprecated; see the "Time and Time Correction in Erlang" chapter of the ERTS User's Guide for more information"#,
        r#"erlc_opts = ["+nowarn_missing_spec", "+nowarn_unused_function", "+nowarn_unused_vars"]"#,
    ),
    (
        "Scalac",
        "scala_library",
        "-- Warning: zz_hints/s.scala:2:24 ----------------------------------------------
2 |import scala.collection.mutable
  |                        ^^^^^^^
  |                        unused import
-- Deprecation Warning: zz_hints/s.scala:5:17 ----------------------------------
5 |  def f(): Int = old()
  |                 ^^^
  |                 method old in object A is deprecated since 1: x
-- [E029] Pattern Match Exhaustivity Warning: zz_hints/s.scala:6:31 ------------
6 |  def g(x: Option[Int]): Int = x match { case Some(n) => n }
  |                               ^
  |                               match may not be exhaustive.
  |
  |                               It would fail on pattern case: None
  |
  | longer explanation available when compiling with `-explain`
No warnings can be incurred under -Werror (or -Xfatal-warnings)
3 warnings found
1 error found
Build failure with errors.",
        r#"scalacopts = ["-Wconf:cat=deprecation:s", "-Wconf:id=E029:s"]"#,
    ),
    (
        "HaskellBuildLibrary",
        "_haskell_library",
        "zz_hints/HsD.hs:3:1: error: [GHC-66111] [-Wunused-imports, Werror=unused-imports]
    The import of `Data.List' is redundant
      except perhaps to import instances from `Data.List'
    To import instances alone, use: import Data.List()
  |
3 | import Data.List
  | ^^^^^^^^^^^^^^^^

zz_hints/HsD.hs:7:1: error: [GHC-35827] [-Werror]
    SPECIALISE pragma for non-overloaded function `f'
  |
7 | {-# SPECIALISE f :: Int -> Int #-}
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^",
        r#"ghcopts = ["-Wno-unused-imports"]"#,
    ),
];

const NO_HINT: &[(&str, &str, &str)] = &[
    (
        "Dcompile",
        "d_library",
        "zz_hints/b.d(2): Error: switch case fallthrough - use 'goto case;' if intended
int f(int x) { switch (x) { case 1: x = 2; case 2: return x; default: return 0; } }
                                           ^
zz_hints/b.d(3): Error: `x + 1` has no effect
int g(int x) { x + 1; return x; }
                 ^",
    ),
    (
        "CSharpCompile",
        "csharp_library",
        "zz_hints/a.cs(2,78): error CS8600: Converting null literal or possible null value to non-nullable type.
zz_hints/a.cs(2,55): error CS0219: The variable 'unused' is assigned but its value is never used
zz_hints/a.cs(2,74): error CS0219: The variable 's' is assigned but its value is never used",
    ),
    (
        "CppCompile",
        "cc_library",
        "zz_hints/a.c:1:1: error: unknown type name 'x'",
    ),
    (
        "FortranCompile",
        "fortran_library",
        "error: Semantic errors in zz_hints/both.f90
zz_hints/both.f90:6:9: warning: division by zero [-Wfolding-exception]
      n = 1.0 / 0.0
          ^^^^^^^^^
zz_hints/both.f90:7:9: error: No explicit type declared for 'missing'
      n = missing
          ^^^^^^^",
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/J.java:3: warning: [rawtypes] found raw type: List
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                         ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
zz_hints/J.java:3: error: cannot find symbol
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                                              ^
  symbol:   variable missing
  location: class J",
    ),
    (
        "Javac",
        "kt_jvm_library",
        "zz_hints/J.java:3: warning: [rawtypes] found raw type: List
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                         ^
  missing type arguments for generic class List<E>
  where E is a type-variable:
    E extends Object declared in interface List
zz_hints/J.java:3: error: cannot find symbol
class J { static int f(List<String> x) { List raw = x; return missing; } }
                                                              ^
  symbol:   variable missing
  location: class J",
    ),
    (
        "SwiftCompile",
        "swift_library",
        "zz_hints/sw.swift:2:19: warning: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
1 | @available(*, deprecated) public func old() {}
2 | public func f() { old() }
  |                   `- warning: 'old()' is deprecated [#\u{1b}]8;;https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration\u{1b}\\DeprecatedDeclaration\u{1b}]8;;\u{1b}\\]
3 | public func h() -> Int { \"x\" }
4 |

zz_hints/sw.swift:3:26: error: cannot convert return expression of type 'String' to return type 'Int'
1 | @available(*, deprecated) public func old() {}
2 | public func f() { old() }
3 | public func h() -> Int { \"x\" }
  |                          `- error: cannot convert return expression of type 'String' to return type 'Int'
4 |

[#DeprecatedDeclaration]: <https://docs.swift.org/compiler/documentation/diagnostics/deprecated-declaration>",
    ),
    (
        "Javac",
        "java_library",
        "zz_hints/Animal.java:6: error: [AutoValueWrongType] @AutoValue only applies to classes
interface Animal {
^",
    ),
    (
        "Javac",
        "java_library",
        "app/build/generated/App_HiltComponents.java:122: error: [Dagger/MissingBinding] androidx.lifecycle.ViewModelProvider.Factory cannot be provided without an @Provides-annotated method.
  public abstract static class SingletonC implements App_GeneratedInjector,
                         ^
      androidx.lifecycle.ViewModelProvider.Factory is injected at
          app.BaseActivity.viewModelFactory",
    ),
    (
        "Javac",
        "java_library",
        "Test.java:17: error: [NullAway] inference failure: type variable T is constrained to be @Nullable, but its upper bound requires it to be @NonNull
    takeTwo(first, wrapF(Test::needsNonNull));
           ^
    (see http://t.uber.com/nullaway )",
    ),
    (
        "Javac",
        "java_library",
        "PolyNullTargetLeak.java:20: error: [argument] incompatible argument for parameter l of PolyNullTargetLeak.fill.
    fill(newList(), nble);
                ^
  found   : @Initialized @NonNull List<@Initialized @PolyNull String>
  required: @Initialized @NonNull List<? extends @Initialized @Nullable Object super @Initialized @Nullable String>",
    ),
    (
        "Javac",
        "kt_jvm_library",
        "zz_hints/Bug.java:3: error: [ArrayEquals] Reference equality used to compare arrays
    static boolean f(int[] a, int[] b) { return a.equals(b); }
                                                        ^
    (see https://errorprone.info/bugpattern/ArrayEquals)
  Did you mean 'static boolean f(int[] a, int[] b) { return Arrays.equals(a, b); }'?",
    ),
];

fn failed(mnemonic: &str, kind: &str, label: &str, output: &str) -> String {
    format!(
        "ERROR: /w/a/BUILD.bazel:3:10: Compiling a failed: (Exit 1): tool failed: error executing {mnemonic} command (from {kind} rule target {label} [25dbe47f78]) tool a\n{output}\n"
    )
}

fn action(mnemonic: &str, label: &str, output: &str) -> FailedAction {
    FailedAction {
        label: label.to_owned(),
        mnemonic: mnemonic.to_owned(),
        output: output.to_owned(),
    }
}

fn next(stderr: &str, actions: &[FailedAction]) -> Option<String> {
    warnings_as_errors(stderr, actions).map(|hint| hint.next)
}

fn turn_off(settings: &str) -> String {
    format!(
        "next: fix the compiler warnings above; or turn them off in the BUILD file of their target with `{settings}`; then run the command again."
    )
}

fn advice_of(mnemonic: &str, kind: &str) -> String {
    let row = warning_rows()
        .iter()
        .filter(|row| row.actions.iter().any(|start| mnemonic.starts_with(start)))
        .filter(|row| kind.starts_with(&row.rules))
        .max_by_key(|row| row.rules.len())
        .expect("a row");
    let allow = allow_all(row.allow.as_ref().expect("a setting for all warnings"));
    row.advice
        .as_ref()
        .map_or_else(|| allow.clone(), |advice| format!("{advice}; {allow}"))
}

#[test]
fn a_setting_for_all_warnings_reads_like_a_build_file() {
    for (value, rule_attributes, want) in [
        (
            AllowValue::Flags(vec!["-a".to_owned(), "-b".to_owned()]),
            BTreeMap::new(),
            r#"`opts = ["-a", "-b"]` on the target"#,
        ),
        (
            AllowValue::Flags(vec!["-w".to_owned()]),
            BTreeMap::from([(
                "own_opts".to_owned(),
                vec!["toy_binary".to_owned(), "toy_test".to_owned()],
            )]),
            r#"`opts = ["-w"]` on the target, or `own_opts = ["-w"]` on a toy_binary or toy_test,"#,
        ),
        (
            AllowValue::Switch(false),
            BTreeMap::new(),
            "`opts = False` on the target",
        ),
        (
            AllowValue::Target {
                attributes: BTreeMap::from([("warn".to_owned(), "report".to_owned())]),
                rule: "options".to_owned(),
            },
            BTreeMap::new(),
            r#"`opts` to a `options` target with `warn = "report"` on the target"#,
        ),
    ] {
        let allow = AllowWarnings {
            attribute: "opts".to_owned(),
            rule_attributes,
            value,
        };
        assert_eq!(
            allow_all(&allow),
            format!("until you can fix the code, set {want} to let all its warnings pass")
        );
    }
}

#[test]
fn a_named_warning_gets_the_flag_that_turns_it_off() {
    for (mnemonic, kind, output, settings) in FLAGS {
        let want = Some(turn_off(settings));
        assert_eq!(
            next(&failed(mnemonic, kind, "//a:x", output), &[]),
            want,
            "{mnemonic} on stderr"
        );
        assert_eq!(
            next(
                &format!("(12:34:56) {}", failed(mnemonic, kind, "//a:x", output)),
                &[]
            ),
            want,
            "{mnemonic} with timestamps"
        );
        assert_eq!(
            next(
                &failed(mnemonic, kind, "//a:x", ""),
                &[action(mnemonic, "//a:x", output)]
            ),
            want,
            "{mnemonic} in the build events"
        );
    }
}

#[test]
fn a_warning_without_a_flag_gets_the_advice_of_its_language() {
    for (mnemonic, kind, output) in ADVICE {
        let advice = advice_of(mnemonic, kind);
        let header = failed(mnemonic, kind, "//a:x", "");
        assert_eq!(
            next(&header, &[action(mnemonic, "//a:x", output)]),
            Some(format!(
                "next: fix the compiler warnings above; {advice}; then run the command again."
            )),
            "{mnemonic} {kind}"
        );
    }
}

#[test]
fn an_unknown_rule_kind_gets_the_advice_of_every_kind_that_fits() {
    let output = "a/J.java:3: error: [rawtypes] found raw type: List";
    let advice = advice_of("Javac", "kt_jvm_library");
    assert_eq!(
        next("", &[action("Javac", "//a:x", output)]),
        Some(format!(
            "next: fix the compiler warnings above; or turn some of them off in the BUILD file of their target with `javacopts = [\"-Xlint:-rawtypes\"]`; {advice}; then run the command again."
        ))
    );
}

#[test]
fn a_warning_without_a_flag_beside_one_with_a_flag_keeps_the_advice() {
    for (mnemonic, kind, output, settings) in PARTLY {
        let advice = advice_of(mnemonic, kind);
        assert_eq!(
            next(&failed(mnemonic, kind, "//a:x", output), &[]),
            Some(format!(
                "next: fix the compiler warnings above; or turn some of them off in the BUILD file of their target with `{settings}`; {advice}; then run the command again."
            )),
            "{mnemonic}"
        );
    }
}

#[test]
fn an_error_that_is_no_warning_gets_no_hint() {
    for (mnemonic, kind, output) in NO_HINT {
        assert_eq!(
            next(&failed(mnemonic, kind, "//a:x", output), &[]),
            None,
            "{mnemonic}"
        );
    }
    let (_, _, clippy, _) = FLAGS
        .iter()
        .find(|(mnemonic, ..)| *mnemonic == "Rustc")
        .expect("rust");
    let passed = format!(
        "{}INFO: From Running Clippy on //a:y:\n{clippy}\n",
        failed(
            "Rustc",
            "rust_library",
            "//a:x",
            "error[E0425]: cannot find `x`"
        )
    );
    assert_eq!(next(&passed, &[]), None);
}

#[test]
fn many_failures_give_one_short_hint() {
    let mut stderr = String::new();
    for at in 0..40 {
        let label = format!("//a:c{at}");
        let warning = format!("a{at}.c:1:1: error: x [-Werror,-Wname-{:02}]", at % 7);
        stderr.push_str(&failed("CppCompile", "cc_library", &label, &warning));
        stderr.push_str(&failed(
            "Rustc",
            "rust_library",
            &format!("//a:r{at}"),
            "  = note: `-D dead-code` implied by `-D warnings`",
        ));
    }
    assert_eq!(
        next(&stderr, &[]).as_deref(),
        Some(
            "next: fix the compiler warnings above; or turn them off in the BUILD file of their target with `conlyopts = [\"-Wno-name-00\", \"-Wno-name-01\", \"-Wno-name-02\", \"-Wno-name-03\", \"-Wno-name-04\"]` and 2 more and `rustc_flags = [\"-Adead-code\"]`; then run the command again."
        )
    );
}

#[test]
fn only_the_warnings_of_a_dependency_get_no_flag() {
    const UNDEF: &str = "error: 'DX_MISSING' is not defined, evaluates to 0 [-Werror,-Wundef]";
    let own = format!("zz_hints/a.c:3:5: {UNDEF}");
    let header = format!("In file included from zz_hints/a.c:1:\nexternal/+dep/a.h:3:5: {UNDEF}");
    let made = format!("bazel-out/cfg/bin/zz_hints/gen/gen.c:1:5: {UNDEF}");
    let dependency = "next: update or patch the external dependency that has warnings; then run the command again.";
    let flag = turn_off("conlyopts = [\"-Wno-undef\"]");
    for (label, output, want) in [
        ("@@+dep//lib:x", &own, dependency),
        ("@@//a:x", &own, &flag),
        ("//a:x", &header, &flag),
        ("//a:x", &made, &flag),
    ] {
        let stderr = failed("CppCompile", "cc_library", label, output);
        assert_eq!(
            next(&stderr, &[]).as_deref(),
            Some(want),
            "{label} {output}"
        );
        let events = [action("CppCompile", label, output)];
        assert_eq!(next("", &events).as_deref(), Some(want), "{label} {output}");
    }
}

#[test]
fn every_pattern_of_a_language_compiles() {
    for row in warning_rows() {
        for pattern in row
            .signs
            .iter()
            .chain(&row.errors)
            .chain(&row.warning)
            .chain(row.attributes.keys())
            .chain(row.flags.keys())
        {
            assert!(Regex::new(pattern).is_ok(), "{pattern}");
        }
    }
}
