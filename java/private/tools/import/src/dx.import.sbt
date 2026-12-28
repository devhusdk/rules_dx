import java.io.File
import java.net.URI
import java.nio.charset.StandardCharsets.UTF_8
import java.nio.file.Files
import sbt.librarymanagement.{MavenRepository, ModuleID}

val dxClasspaths = Set(
  "compile",
  "compile-internal",
  "it",
  "optional",
  "plugin",
  "provided",
  "runtime",
  "runtime-internal",
  "test",
  "test-internal"
)

val dxRunClasspaths = Set("compile", "optional", "runtime", "runtime-internal")

val dxTestClasspaths = Set("it", "provided", "test", "test-internal")

val dxStandardLibraries = Set("scala-library", "scala3-library", "scala3-library_3")

def dxText(value: String): String =
  value.map {
    case '"'                 => "\\\""
    case '\\'                => "\\\\"
    case other if other < 32 => "\\u%04x".format(other.toInt)
    case other               => other.toString
  }.mkString("\"", "", "\"")

def dxList(values: Seq[String]): String = values.mkString("[", ",", "]")

def dxTexts(values: Seq[String]): String = dxList(values.distinct.sorted.map(dxText))

def dxFields(entries: Seq[(String, String)]): String =
  entries.map { case (name, value) => s"${dxText(name)}:$value" }.mkString("{", ",", "}")

def dxModule(id: ModuleID): String = s"${id.organization}:${id.name}"

def dxNames(configurations: Option[String]): Seq[String] =
  configurations.toSeq.flatMap(_.split("[;,]")).map(_.split("->").head.trim.toLowerCase)

def dxRuns(configurations: Option[String]): Boolean = {
  val names = dxNames(configurations)
  names.isEmpty || names.exists(dxRunClasspaths)
}

def dxIsTested(configurations: Option[String]): Boolean =
  dxRuns(configurations) || dxNames(configurations).exists(dxTestClasspaths)

def dxLibrary(id: ModuleID): String = {
  val artifact = id.explicitArtifacts.headOption
  dxFields(
    Seq(
      "artifact" -> dxText(id.name),
      "exclusions" -> dxTexts(id.exclusions.map(rule => s"${rule.organization}:${rule.name}")),
      "group" -> dxText(id.organization),
      "runtime" -> dxRuns(id.configurations).toString,
      "test_runtime" -> dxIsTested(id.configurations).toString,
      "version" -> dxText(id.revision)
    ) ++
      artifact.flatMap(_.classifier).map(name => "classifier" -> dxText(name)) ++
      artifact.map(found => "packaging" -> dxText(found.`type`))
  )
}

def dxIsStandard(id: ModuleID): Boolean = id.organization == "org.scala-lang" && dxStandardLibraries(id.name)

def dxIsUsed(id: ModuleID): Boolean = {
  val names = dxNames(id.configurations)
  names.isEmpty || names.exists(dxClasspaths)
}

def dxIsForJvm(module: ModuleID, platform: Option[String]): Boolean =
  platform.forall(_ == "jvm") && !module.name.matches(".*_(sjs|native)[0-9].*")

def dxWithoutLogin(root: String): Option[String] = {
  val uri = new URI(root)
  if (uri.getScheme == "file") None
  else Some(new URI(uri.getScheme, null, uri.getHost, uri.getPort, uri.getPath, null, null).toString)
}

def dxBuildFile(base: File): File =
  Iterator
    .iterate(base)(_.getParentFile)
    .takeWhile(_ != null)
    .map(new File(_, "build.sbt"))
    .find(_.isFile)
    .getOrElse(new File(base, "build.sbt"))

def dxBuildPlugins(report: Option[UpdateReport]): Seq[String] =
  report.toSeq
    .flatMap(_.configurations)
    .flatMap(_.modules)
    .map(_.module)
    .filter(id => id.extraAttributes.contains("sbtVersion") || id.name.matches(".*_sbt[0-9].*"))
    .filterNot(_.organization == "org.scala-sbt")
    .map(id => s"${id.organization}:${id.name.replaceFirst("_sbt[0-9].*", "")}")

def dxWrite(state: State): State = {
  val out = new File(System.getProperty("dx.import.out"))
  val extracted = Project.extract(state)
  def namedIn(ref: ProjectRef): ModuleID => ModuleID =
    CrossVersion(extracted.get(ref / scalaVersion), extracted.get(ref / scalaBinaryVersion))
  extracted.structure.allProjectRefs.foreach { ref =>
    val named = namedIn(ref)
    val module = named(extracted.get(ref / projectID))
    val isWanted = dxIsForJvm(module, extracted.getOpt(ref / SettingKey[String]("platform")))
    val declared = extracted.get(ref / libraryDependencies).filterNot(dxIsStandard).filter(_ => isWanted).map(named)
    val (libraries, unused) = declared.partition(dxIsUsed)
    val excluded = extracted.get(ref / excludeDependencies).filter(_ => isWanted)
    val managed = extracted.get(ref / dependencyOverrides).filter(_ => isWanted).map(named)
    val jars = Option(extracted.get(ref / unmanagedBase).listFiles).toSeq.flatten.filter(_.getName.endsWith(".jar"))
    val projects = Project.getProject(ref, extracted.structure).toSeq.flatMap(_.dependencies).filter(_ => isWanted)
    def modulesOf(wanted: Option[String] => Boolean): Seq[String] =
      projects
        .filter(needed => wanted(needed.configuration))
        .map(needed => dxModule(namedIn(needed.project)(extracted.get(needed.project / projectID))))
    val repositories = extracted.get(ref / resolvers).collect { case found: MavenRepository => found.root }
    val report = dxFields(
      Seq(
        "excluded" -> dxTexts(excluded.map(rule => s"${rule.organization}:${rule.name}")),
        "file" -> dxText(dxBuildFile(extracted.get(ref / baseDirectory)).getPath),
        "jars" -> dxTexts(jars.map(_.getPath)),
        "libraries" -> dxList(libraries.map(dxLibrary)),
        "listed" -> "true",
        "makes_plugins" -> extracted.get(ref / sbtPlugin).toString,
        "managed" -> dxTexts(
          managed.filterNot(_.organization == "org.scala-lang").map(id => s"${dxModule(id)}:${id.revision}")
        ),
        "module" -> dxText(dxModule(module)),
        "plugins" -> dxTexts(
          dxBuildPlugins(extracted.structure.units(ref.build).unit.plugins.pluginData.report)
        ),
        "repositories" -> dxTexts(repositories.flatMap(root => dxWithoutLogin(root))),
        "runtime_projects" -> dxTexts(modulesOf(dxRuns)),
        "test_projects" -> dxTexts(modulesOf(dxIsTested)),
        "unused" -> dxTexts(unused.map(dxModule))
      ) ++
        Some(extracted.get(ref / scalaVersion))
          .filter(_ => isWanted && extracted.get(ref / autoScalaLibrary))
          .map(found => "scala" -> dxText(found))
    )
    Files.write(File.createTempFile("project", ".json", out).toPath, report.getBytes(UTF_8))
  }
  state
}

Global / commands += Command.command("dxImportProject")(state => dxWrite(state))
