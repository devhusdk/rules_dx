package dx.quality.worker;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.DigestInputStream;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Optional;
import java.util.StringJoiner;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The copies a worker opens instead of the jars of its requests. Compilers and tools keep jars open
 * for later requests, and Windows deletes no open file, so Bazel could not replace its own. A copy
 * belongs to one content at one path, so an open one is never out of date.
 */
public final class JarCopies {
  /** The name suffix of the files that are copied. */
  private static final String JAR = ".jar";

  /** Separates the jars of one request value. */
  private static final String TAB = "\t";

  /** The request key of an argument for another process, which opens the jar itself. */
  private static final String ARGUMENT = "arg=";

  /** The directory the copies go to, or nothing if the jars themselves are opened. */
  private final Optional<Path> directory;

  /** The copy of each content and path. */
  private final Map<String, Path> copies = new ConcurrentHashMap<>();

  /** The path of the request for each copy. */
  private final OriginalPaths originals;

  private JarCopies(final Optional<Path> directory) {
    this.directory = directory;
    this.originals = new OriginalPaths(directory.map(path -> path.toFile().getName()).orElse(""));
  }

  /**
   * Copies on Windows; elsewhere an open file can be deleted, so the jars themselves are opened.
   */
  static JarCopies ofHost() throws IOException {
    return System.getProperty("os.name").toLowerCase(Locale.ROOT).startsWith("windows")
        ? in(Path.of(System.getProperty("java.io.tmpdir")))
        : none();
  }

  /** Opens the jars themselves. */
  public static JarCopies none() {
    return new JarCopies(Optional.empty());
  }

  /** Copies to a new directory in {@code parent} and deletes those of workers that ended. */
  public static JarCopies in(final Path parent) throws IOException {
    return new JarCopies(Optional.of(CopyDirectory.create(parent)));
  }

  /** The request {@code lines} with a copy for every jar that {@code inputs} has a digest of. */
  List<String> request(final List<String> lines, final Object inputs) throws IOException {
    if (this.directory.isEmpty()) {
      return lines;
    }
    final Map<String, String> digests = digests(inputs);
    final List<String> opened = new ArrayList<>();
    for (final String line : lines) {
      opened.add(line.startsWith(ARGUMENT) ? line : request(line, digests));
    }
    return opened;
  }

  private String request(final String line, final Map<String, String> digests) throws IOException {
    final int value = line.indexOf('=') + 1;
    final StringJoiner opened = new StringJoiner(TAB, line.substring(0, value), "");
    for (final String part : line.substring(value).split(TAB, -1)) {
      final String digest = digests.get(part);
      opened.add(digest == null ? part : copy(digest, part, Path.of(part), part));
    }
    return opened.toString();
  }

  private static Map<String, String> digests(final Object inputs) {
    final Map<String, String> digests = new ConcurrentHashMap<>();
    if (inputs instanceof List<?> files) {
      for (final Object file : files) {
        if (file instanceof Map<?, ?> input
            && input.get("path") instanceof String path
            && path.endsWith(JAR)
            && input.get("digest") instanceof String digest
            && !digest.isEmpty()) {
          digests.put(path, digest);
        }
      }
    }
    return digests;
  }

  /**
   * The class path {@code value} with a copy for every jar. Its jars have a new {@code directory}
   * in each request and no digest from Bazel, so a copy belongs to the path inside the directory.
   */
  public String classpath(final String value, final Path directory) throws IOException {
    if (this.directory.isEmpty()) {
      return value;
    }
    final StringJoiner opened = new StringJoiner(File.pathSeparator);
    for (final String part : value.split(File.pathSeparator, -1)) {
      final Path jar = directory.resolve(part);
      if (part.endsWith(JAR) && Files.isRegularFile(jar)) {
        final Path inside = jar.startsWith(directory) ? directory.relativize(jar) : jar;
        opened.add(copy(sha256(jar), inside.toString(), jar, part));
      } else {
        opened.add(part);
      }
    }
    return opened.toString();
  }

  private static String sha256(final Path file) throws IOException {
    try (DigestInputStream in =
        new DigestInputStream(Files.newInputStream(file), MessageDigest.getInstance("SHA-256"))) {
      in.transferTo(OutputStream.nullOutputStream());
      return HexFormat.of().formatHex(in.getMessageDigest().digest());
    } catch (NoSuchAlgorithmException err) {
      throw new IOException("the running JVM has no SHA-256", err);
    }
  }

  /** The copy of {@code jar}, which the request names {@code original}. */
  private String copy(final String digest, final String path, final Path jar, final String original)
      throws IOException {
    final String key = digest + TAB + path;
    final Path known = copies.get(key);
    if (known != null) {
      originals.put(known, original);
      return known.toString();
    }
    final Path own = directory.orElseThrow().resolve(String.valueOf(copies.size()));
    final Path copy = own.resolve(jar.toFile().getName());
    originals.put(copy, original);
    Files.createDirectories(own);
    // Why: Files.copy(Path, Path) keeps the read-only flag of Bazel's outputs on Windows, which
    // then deletes no such file.
    try (InputStream in = Files.newInputStream(jar)) {
      Files.copy(in, copy, StandardCopyOption.REPLACE_EXISTING);
    }
    copies.put(key, copy);
    return copy.toString();
  }

  /** The output {@code bytes} with the path of the request for every copy they name. */
  public byte[] restored(final byte[] bytes) {
    return originals.in(bytes);
  }
}
