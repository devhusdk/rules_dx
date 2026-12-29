package dx.quality.kotlinc;

import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** Sorts the classpath jars by how their packages match the names in the sources. */
final class UnnamedJars {
  /** A package declaration. */
  private static final Pattern PACKAGE =
      Pattern.compile("(?m)^\\s*package\\s+([\\p{L}\\p{N}_$.]+)");

  /** A dotted name, as imports and qualified references spell one. */
  private static final Pattern NAME =
      Pattern.compile("[\\p{L}_$][\\p{L}\\p{N}_$]*(?:\\.(?:[\\p{L}_$][\\p{L}\\p{N}_$]*|\\*))+");

  private UnnamedJars() {}

  static Set<String> named(final List<String> sources) throws IOException {
    final Set<String> named = new HashSet<>();
    for (final String source : sources) {
      named.addAll(packages(Files.readString(Path.of(source), StandardCharsets.UTF_8)));
    }
    return named;
  }

  static List<String> in(final List<String> classpath, final Set<String> named) throws IOException {
    final List<String> unnamed = new ArrayList<>();
    for (final String jar : classpath) {
      if (!holdsAny(jar, named)) {
        unnamed.add(jar);
      }
    }
    return unnamed;
  }

  static List<String> relocated(final List<String> classpath, final Set<String> named)
      throws IOException {
    final List<String> relocated = new ArrayList<>();
    for (final String jar : classpath) {
      if (holdsRelocated(jar, named)) {
        relocated.add(jar);
      }
    }
    return relocated;
  }

  private static boolean holdsRelocated(final String jar, final Set<String> named)
      throws IOException {
    try (ZipFile zip = new ZipFile(jar)) {
      final Set<String> directories = classPackages(zip);
      for (final ZipEntry entry : Collections.list(zip.entries())) {
        if (!entry.getName().endsWith(".kotlin_module")) {
          continue;
        }
        final String module = latin1(zip, entry);
        for (final String name : named) {
          if (!name.isEmpty()
              && name.length() <= Byte.MAX_VALUE
              && !directories.contains(name)
              && module.contains(field(name))) {
            return true;
          }
        }
      }
      return false;
    }
  }

  private static String latin1(final ZipFile zip, final ZipEntry entry) throws IOException {
    try (InputStream in = zip.getInputStream(entry)) {
      return new String(in.readAllBytes(), StandardCharsets.ISO_8859_1);
    }
  }

  private static String field(final String packageName) {
    final byte[] bytes = packageName.getBytes(StandardCharsets.UTF_8);
    return "\n" + (char) bytes.length + new String(bytes, StandardCharsets.ISO_8859_1);
  }

  private static Set<String> packages(final String source) {
    final String text = source.replace("`", "");
    final Set<String> found = new HashSet<>();
    final Matcher declared = PACKAGE.matcher(text);
    found.add(declared.find() ? declared.group(1) : "");
    final Matcher names = NAME.matcher(text);
    while (names.find()) {
      final List<String> segments = Arrays.asList(names.group().split("\\."));
      found.add(String.join(".", segments.subList(0, segments.size() - 1)));
      int type = 0;
      while (type < segments.size() && !Character.isUpperCase(segments.get(type).charAt(0))) {
        type++;
      }
      found.add(String.join(".", segments.subList(0, type)));
    }
    return found;
  }

  private static boolean holdsAny(final String jar, final Set<String> packages) throws IOException {
    try (ZipFile zip = new ZipFile(jar)) {
      return classPackages(zip).stream().anyMatch(packages::contains);
    }
  }

  private static Set<String> classPackages(final ZipFile zip) {
    return zip.stream()
        .map(ZipEntry::getName)
        .filter(name -> name.endsWith(".class") && !name.startsWith("META-INF/"))
        .map(name -> name.substring(0, Math.max(name.lastIndexOf('/'), 0)).replace('/', '.'))
        .collect(Collectors.toSet());
  }
}
