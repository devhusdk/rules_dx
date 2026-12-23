import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.URI;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Enumeration;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.jar.JarFile;
import java.util.jar.Manifest;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import java.util.zip.ZipOutputStream;
import javax.tools.FileObject;
import javax.tools.ForwardingJavaFileManager;
import javax.tools.JavaCompiler;
import javax.tools.JavaFileObject;
import javax.tools.SimpleJavaFileObject;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;

/**
 * Compiles sources against a jar and writes a copy of the jar whose classes for those sources are
 * the compiled ones.
 *
 * <p>Usage: {@code java PatchJar.java <jar> <output> <release> <source>...}
 */
public final class PatchJar {
  public static void main(String[] args) throws IOException {
    if (args.length < 4) {
      System.err.println("usage: PatchJar <jar> <output> <release> <source>...");
      System.exit(2);
    }
    Path jar = Path.of(args[0]);
    Path output = Path.of(args[1]);
    Map<String, byte[]> classes = compile(jar, args[2], List.of(args).subList(3, args.length));
    write(jar, output, classes);
  }

  private static Map<String, byte[]> compile(Path jar, String release, List<String> sources)
      throws IOException {
    JavaCompiler javac = ToolProvider.getSystemJavaCompiler();
    if (javac == null) {
      throw new IllegalStateException("the Java runtime has no compiler");
    }
    Map<String, byte[]> classes = new TreeMap<>();
    try (StandardJavaFileManager files = javac.getStandardFileManager(null, null, null);
        InMemoryClasses memory = new InMemoryClasses(files, classes)) {
      List<String> options =
          new ArrayList<>(
              List.of(
                  "-source",
                  release,
                  "-target",
                  release,
                  "--system",
                  System.getProperty("java.home"),
                  "-g",
                  "-proc:none",
                  "-implicit:none",
                  "-classpath",
                  jar.toString()));
      for (String exported : addExports(jar)) {
        options.add("--add-exports");
        options.add(exported + "=ALL-UNNAMED");
      }
      List<Path> paths = new ArrayList<>();
      for (String source : sources) {
        paths.add(Path.of(source));
      }
      boolean ok =
          javac.getTask(null, memory, null, options, null, files.getJavaFileObjectsFromPaths(paths))
              .call();
      if (!ok) {
        System.exit(1);
      }
    }
    return classes;
  }

  /** The JDK packages that the jar's manifest opens to its classes when it runs. */
  private static List<String> addExports(Path jar) throws IOException {
    try (JarFile file = new JarFile(jar.toFile())) {
      Manifest manifest = file.getManifest();
      String exports =
          manifest == null ? null : manifest.getMainAttributes().getValue("Add-Exports");
      return exports == null ? List.of() : List.of(exports.strip().split("\\s+"));
    }
  }

  /** Copies the jar without the old classes of each compiled type, then adds the new ones. */
  private static void write(Path jar, Path output, Map<String, byte[]> classes)
      throws IOException {
    List<String> topLevel = new ArrayList<>();
    for (String name : classes.keySet()) {
      if (!name.contains("$")) {
        topLevel.add(name.substring(0, name.length() - ".class".length()));
      }
    }
    try (ZipFile in = new ZipFile(jar.toFile());
        ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(output))) {
      long time = -1;
      Enumeration<? extends ZipEntry> entries = in.entries();
      while (entries.hasMoreElements()) {
        ZipEntry entry = entries.nextElement();
        if (replaced(entry.getName(), topLevel)) {
          time = entry.getTime();
          continue;
        }
        ZipEntry copy = new ZipEntry(entry.getName());
        copy.setTime(entry.getTime());
        out.putNextEntry(copy);
        in.getInputStream(entry).transferTo(out);
        out.closeEntry();
      }
      if (time == -1) {
        throw new IllegalStateException(jar + " has none of the compiled classes " + topLevel);
      }
      for (Map.Entry<String, byte[]> entry : classes.entrySet()) {
        ZipEntry added = new ZipEntry(entry.getKey());
        added.setTime(time);
        out.putNextEntry(added);
        out.write(entry.getValue());
        out.closeEntry();
      }
    }
  }

  private static boolean replaced(String name, List<String> topLevel) {
    for (String type : topLevel) {
      if (name.equals(type + ".class")
          || (name.startsWith(type + "$") && name.endsWith(".class"))) {
        return true;
      }
    }
    return false;
  }

  /** Keeps compiled classes in memory, keyed by jar entry name. */
  private static final class InMemoryClasses
      extends ForwardingJavaFileManager<StandardJavaFileManager> {
    private final Map<String, byte[]> classes;

    InMemoryClasses(StandardJavaFileManager files, Map<String, byte[]> classes) {
      super(files);
      this.classes = classes;
    }

    @Override
    public JavaFileObject getJavaFileForOutput(
        Location location, String className, JavaFileObject.Kind kind, FileObject sibling) {
      String name = className.replace('.', '/') + kind.extension;
      return new SimpleJavaFileObject(URI.create("mem:///" + name), kind) {
        @Override
        public OutputStream openOutputStream() {
          return new ByteArrayOutputStream() {
            @Override
            public void close() {
              classes.put(name, toByteArray());
            }
          };
        }
      };
    }
  }
}
