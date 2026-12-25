package dx.quality.scalac;

import dx.quality.worker.Diagnostics;
import dx.quality.worker.Diagnostics.Entry;
import java.io.IOException;
import java.lang.reflect.Method;
import java.util.List;
import java.util.Map;
import java.util.Objects;

/** Runs scalac 2 by reflection: {@code Global} with a {@code StoreReporter}. */
final class Scala2Frontend {
  private Scala2Frontend() {}

  static void compile(
      final ClassLoader loader,
      final List<String> args,
      final List<String> inputs,
      final List<Entry> entries,
      final Map<String, String> names)
      throws IOException, ReflectiveOperationException {
    final Class<?> settingsClass = loader.loadClass("scala.tools.nsc.Settings");
    final Class<?> reporterClass = loader.loadClass("scala.tools.nsc.reporters.Reporter");
    final Class<?> storeClass = loader.loadClass("scala.tools.nsc.reporters.StoreReporter");
    final Class<?> globalClass = loader.loadClass("scala.tools.nsc.Global");
    final Class<?> runClass = loader.loadClass("scala.tools.nsc.Global$Run");
    final Class<?> listClass = loader.loadClass("scala.collection.immutable.List");

    final Object settings = settingsClass.getConstructor().newInstance();
    final Object parsed =
        settingsClass
            .getMethod("processArguments", listClass, boolean.class)
            .invoke(settings, listOf(loader, listClass, args), true);
    final Object result = parsed.getClass().getMethod("_1").invoke(parsed);
    if (!Objects.equals(result, true)) {
      throw new IOException("scalac rejected its options: " + args);
    }
    final Object reporter = storeClass.getConstructor(settingsClass).newInstance(settings);
    final Object global =
        globalClass.getConstructor(settingsClass, reporterClass).newInstance(settings, reporter);
    final Object compileRun = runClass.getConstructor(globalClass).newInstance(global);
    runClass.getMethod("compile", listClass).invoke(compileRun, listOf(loader, listClass, inputs));
    reporterClass.getMethod("finish").invoke(reporter);
    collect(storeClass.getMethod("infos").invoke(reporter), entries, names);
  }

  private static Object listOf(
      final ClassLoader loader, final Class<?> listClass, final List<String> values)
      throws ReflectiveOperationException {
    final Method prepend = listClass.getMethod("$colon$colon", Object.class);
    Object list = loader.loadClass("scala.collection.immutable.Nil$").getField("MODULE$").get(null);
    for (int index = values.size() - 1; index >= 0; index--) {
      list = prepend.invoke(list, values.get(index));
    }
    return list;
  }

  private static void collect(
      final Object infos, final List<Entry> entries, final Map<String, String> names)
      throws ReflectiveOperationException {
    final Object iterator = infos.getClass().getMethod("iterator").invoke(infos);
    final Method more = iterator.getClass().getMethod("hasNext");
    final Method next = iterator.getClass().getMethod("next");
    while ((Boolean) more.invoke(iterator)) {
      record(next.invoke(iterator), entries, names);
    }
  }

  private static void record(
      final Object info, final List<Entry> entries, final Map<String, String> names)
      throws ReflectiveOperationException {
    final Class<?> type = info.getClass();
    final String severity =
        switch (String.valueOf(type.getMethod("severity").invoke(info))) {
          case "ERROR" -> "error";
          case "WARNING" -> "warning";
          case "INFO" -> "note";
          default -> null;
        };
    if (severity == null) {
      return;
    }
    final String message = String.valueOf(type.getMethod("msg").invoke(info));
    final Place place = locate(type.getMethod("pos").invoke(info), names);
    final String code = ScalacCheck.codeOf(severity, place.file(), message);
    entries.add(
        new Entry(
            place.file(),
            place.line(),
            place.column(),
            severity,
            code,
            Diagnostics.stable(message, names)));
  }

  private static Place locate(final Object pos, final Map<String, String> names)
      throws ReflectiveOperationException {
    if (!(Boolean) pos.getClass().getMethod("isDefined").invoke(pos)) {
      return Place.nowhere();
    }
    final Object source = pos.getClass().getMethod("source").invoke(pos);
    final String path = String.valueOf(source.getClass().getMethod("path").invoke(source));
    final int lineNumber = ((Number) pos.getClass().getMethod("line").invoke(pos)).intValue();
    final int point = ((Number) pos.getClass().getMethod("point").invoke(pos)).intValue();
    final int start =
        ((Number)
                source
                    .getClass()
                    .getMethod("lineToOffset", int.class)
                    .invoke(source, lineNumber - 1))
            .intValue();
    if (lineNumber <= 0 || point < start) {
      return Place.nowhere();
    }
    return new Place(
        names.getOrDefault(path, ScalacCheck.relativeToWorkingDirectory(path)),
        lineNumber,
        (long) point - start + 1);
  }

  private record Place(String file, long line, long column) {
    private static Place nowhere() {
      return new Place("", 0, 0);
    }
  }
}
