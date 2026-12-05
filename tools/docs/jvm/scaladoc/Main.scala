package dx.docs.scaladoc

import dx.docs.jvm.ApiRecordWriter

import java.io.File
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths
import scala.jdk.CollectionConverters._
import scala.tools.nsc.doc
import scala.tools.nsc.doc.DocFactory
import scala.tools.nsc.reporters.StoreReporter

/** Runs the Scala 2.13 Scaladoc model in-process and writes one API record
  * file.
  */
object Main {
  private val ToolName = "scaladoc"
  private val Flags =
    List(
      "--srcs-manifest",
      "--classpath-file",
      "--own-jars-file",
      "--release",
      "--out"
    )

  def main(args: Array[String]): Unit = {
    val code =
      try run(args)
      catch {
        case error: Exception =>
          System.err.println(
            s"scaladoc_extract: ${Option(error.getMessage).getOrElse(error.toString)}"
          )
          1
      }
    sys.exit(code)
  }

  private val Ok: Either[Int, Unit] = Right[Int, Unit](())

  private def failure(message: String): Either[Int, Unit] = {
    System.err.println(s"scaladoc_extract: $message")
    Left[Int, Unit](1)
  }

  private def usage(message: String): Either[Int, Unit] = {
    System.err.println(s"scaladoc_extract: $message")
    System.err.println(
      s"usage: scaladoc_extract ${Flags.map(_ + " VALUE").mkString(" ")}"
    )
    Left[Int, Unit](2)
  }

  private def require(ok: Boolean)(
      otherwise: => Either[Int, Unit]
  ): Either[Int, Unit] =
    if (ok) Ok else otherwise

  private def lines(path: String): List[String] =
    Files
      .readAllLines(Paths.get(path), StandardCharsets.UTF_8)
      .asScala
      .toList
      .filter(_.nonEmpty)

  private def run(args: Array[String]): Int = {
    val outcome = for {
      _ <- require(
        scala.util.Properties.versionNumberString.startsWith("2.13.")
      )(
        failure("only Scala 2.13 is supported")
      )
      _ <- require(args.length % 2 < 1)(usage("every flag needs a value"))
      flags = args.grouped(2).map(pair => pair(0) -> pair(1)).toMap
      _ <- flags.keys
        .find(!Flags.contains(_))
        .fold(Ok)(unknown => usage(s"unknown argument '$unknown'"))
      _ <- require(Flags.forall(flags.contains))(
        usage(s"${Flags.mkString(", ")} are required")
      )
      sources = lines(flags("--srcs-manifest")).map(_.split('\t')(0))
      _ <- sources
        .find(source => !Files.isRegularFile(Paths.get(source)))
        .fold(Ok)(missing => failure(s"missing source $missing"))
      _ <- require(sources.nonEmpty)(
        failure("the srcs manifest lists no sources")
      )
      ownJars = lines(flags("--own-jars-file")).toSet
      // The classpath file lists every jar once in build order; sorting keeps the
      // output stable.
      classpath = lines(flags("--classpath-file"))
        .filterNot(ownJars.contains)
        .sorted
      _ <- classpath
        .find(entry => !Files.exists(Paths.get(entry)))
        .fold(Ok)(missing => failure(s"missing classpath entry $missing"))
      out = Paths.get(flags("--out"))
      _ <- clear(out)
      _ <- withScratch(scratch =>
        generate(
          sources,
          classpath.map(entry => new File(entry).getAbsolutePath),
          out,
          scratch
        )
      )
    } yield ()
    outcome.fold(identity, _ => 0)
  }

  private def collect(sink: java.util.List[String])(message: String): Unit =
    sink.add(message) match { case _ => () }

  private def clear(out: Path): Either[Int, Unit] = {
    Files.deleteIfExists(out) match { case _ => Ok }
  }

  private def withScratch(
      body: Path => Either[Int, Unit]
  ): Either[Int, Unit] = {
    val scratch = Files.createTempDirectory("dx-scaladoc")
    try body(scratch)
    finally deleteTree(scratch)
  }

  private def generate(
      sources: List[String],
      classpath: List[String],
      out: Path,
      scratch: Path
  ): Either[Int, Unit] = {
    val problems = new java.util.ArrayList[String]()
    val settings = new doc.Settings(
      collect(problems),
      collect(problems)
    )
    // The compiler cannot run without scala-library; fall back to the one this adapter runs on.
    val library = classOf[
      scala.Option[_]
    ].getProtectionDomain.getCodeSource.getLocation.toURI
    val withLibrary =
      if (
        classpath
          .exists(entry => new File(entry).getName.startsWith("scala-library"))
      ) classpath
      else classpath ++ List(new File(library).getAbsolutePath)
    settings.classpath.value = withLibrary.mkString(File.pathSeparator)
    settings.outdir.value = scratch.toString
    // Every classpath jar is an "external" library, so links into dependencies resolve to
    // their templates; the URL is never used.
    settings.docExternalDoc.value = classpath
      .filter(_.endsWith(".jar"))
      .map(jar => s"$jar#https://dx.invalid/")
    val reporter = new StoreReporter(settings)
    val universe =
      new DocFactory(reporter, settings).makeUniverse(
        Left[List[String], String](sources)
      )
    val errors = reporter.infos
      .filter(_.severity.equals(reporter.ERROR))
      .map(info => position(info.pos) + ": " + info.msg)
      .toList
    val reported = errors ++ problems.asScala.toList
    if (reported.nonEmpty) {
      reported.foreach(error => System.err.println(s"scaladoc_extract: $error"))
      Left[Int, Unit](1)
    } else
      for {
        documented <- universe.toRight {
          System.err.println(
            "scaladoc_extract: the sources could not be documented"
          )
          1
        }
        symbols <- new Model(
          sources
            .map(source =>
              Paths.get(source).toAbsolutePath.normalize.toString -> source
            )
            .toMap
        ).symbols(documented).left.map { problem =>
          System.err.println(s"scaladoc_extract: $problem")
          1
        }
        _ <- require(symbols.nonEmpty)(
          failure("no public declarations in the sources")
        )
        _ <- symbols
          .find(_.signature.contains("<error>"))
          .fold(Ok)(unresolved =>
            failure(
              s"unresolved type in ${unresolved.qualified}: ${unresolved.signature}"
            )
          )
      } yield ApiRecordWriter.write(
        out,
        "scala",
        ToolName,
        scala.util.Properties.versionNumberString,
        symbols.asJava
      )
  }

  private def position(pos: scala.reflect.internal.util.Position): String =
    if (pos.isDefined) s"${pos.source.path}:${pos.line}" else "<no position>"

  private def deleteTree(root: Path): Unit = {
    val stream = Files.walk(root)
    try
      stream.iterator().asScala.toList.reverse.foreach(Files.deleteIfExists(_))
    finally stream.close()
  }
}
