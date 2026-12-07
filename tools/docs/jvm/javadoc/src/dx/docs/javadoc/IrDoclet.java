package dx.docs.javadoc;

import com.sun.source.tree.CompilationUnitTree;
import com.sun.source.util.DocTrees;
import com.sun.source.util.SourcePositions;
import com.sun.source.util.TreePath;
import dx.docs.jvm.ApiRecordWriter;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.function.Consumer;
import javax.lang.model.SourceVersion;
import javax.lang.model.element.AnnotationMirror;
import javax.lang.model.element.AnnotationValue;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.PackageElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;
import javax.lang.model.util.ElementFilter;
import javax.lang.model.util.Elements;
import javax.lang.model.util.Types;
import javax.tools.Diagnostic;
import jdk.javadoc.doclet.Doclet;
import jdk.javadoc.doclet.DocletEnvironment;
import jdk.javadoc.doclet.Reporter;

/** Writes the public API of the documented sources as "jvm api v1" records. */
public final class IrDoclet implements Doclet {
  private static final List<String> TYPE_MODIFIERS =
      Arrays.asList("public", "protected", "abstract", "static", "final", "sealed", "non-sealed");
  private static final List<String> MEMBER_MODIFIERS =
      Arrays.asList(
          "public",
          "protected",
          "abstract",
          "static",
          "final",
          "default",
          "synchronized",
          "native");

  private Reporter reporter;
  private Path out;
  private Path manifest;

  private Names names;
  private Docs docs;
  private Elements elements;
  private DocTrees trees;
  private Map<Path, String> files;
  private final List<ApiRecordWriter.Symbol> symbols = new ArrayList<>();
  private final Set<Element> seen = new HashSet<>();
  private boolean failed;

  @Override
  public void init(final Locale locale, final Reporter reporter) {
    this.reporter = reporter;
  }

  @Override
  public String getName() {
    return "dx-ir";
  }

  @Override
  public Set<? extends Option> getSupportedOptions() {
    final Set<Option> options = new LinkedHashSet<>();
    options.add(new PathOption("--dx-out", path -> out = path));
    options.add(new PathOption("--dx-manifest", path -> manifest = path));
    return options;
  }

  @Override
  public SourceVersion getSupportedSourceVersion() {
    return SourceVersion.latest();
  }

  @Override
  public boolean run(final DocletEnvironment environment) {
    if (out == null || manifest == null) {
      reporter.print(Diagnostic.Kind.ERROR, "--dx-out and --dx-manifest are required");
      return false;
    }
    try {
      files = readManifest();
    } catch (IOException error) {
      reporter.print(Diagnostic.Kind.ERROR, "cannot read " + manifest + ": " + error.getMessage());
      return false;
    }
    elements = environment.getElementUtils();
    final Types types = environment.getTypeUtils();
    trees = environment.getDocTrees();
    names = new Names(types);
    docs = new Docs(trees, names, elements, types);
    emitRoots(environment);
    if (failed) {
      return false;
    }
    try {
      ApiRecordWriter.write(out, "java", "javadoc", Runtime.version().toString(), symbols);
    } catch (IOException error) {
      reporter.print(Diagnostic.Kind.ERROR, "cannot write " + out + ": " + error.getMessage());
      return false;
    }
    return true;
  }

  private void emitRoots(final DocletEnvironment environment) {
    final Set<Element> roots = new LinkedHashSet<>();
    roots.addAll(environment.getSpecifiedElements());
    roots.addAll(environment.getIncludedElements());
    for (final PackageElement element : ElementFilter.packagesIn(roots)) {
      pack(element);
    }
    for (final TypeElement element : ElementFilter.typesIn(roots)) {
      if (element.getEnclosingElement() instanceof PackageElement) {
        type(environment, element);
      }
    }
  }

  private Map<Path, String> readManifest() throws IOException {
    final Map<Path, String> map = new HashMap<>();
    for (final String line : Files.readAllLines(manifest, StandardCharsets.UTF_8)) {
      if (line.isEmpty()) {
        continue;
      }
      final String exec = line.split("\t", -1)[0];
      map.put(Paths.get(exec).toAbsolutePath().normalize(), exec);
    }
    return map;
  }

  private void pack(final PackageElement element) {
    if (element.isUnnamed() || trees.getPath(element) == null || !seen.add(element)) {
      return;
    }
    emit(
        element,
        "package",
        Names.qualified(element),
        null,
        element.getQualifiedName().toString(),
        null);
  }

  private void type(final DocletEnvironment environment, final TypeElement element) {
    if (!seen.add(element) || !environment.isIncluded(element) || !isPublic(element)) {
      return;
    }
    if (explicit(element)) {
      emit(element, kindOf(element), Names.qualified(element), null, typeSignature(element), null);
    }
    for (final Element member : element.getEnclosedElements()) {
      if (!environment.isIncluded(member) || !isPublic(member) || !explicit(member)) {
        continue;
      }
      emitMember(environment, element, member);
    }
  }

  private void emitMember(
      final DocletEnvironment environment, final TypeElement owner, final Element member) {
    switch (member.getKind()) {
      case CLASS, INTERFACE, ENUM, ANNOTATION_TYPE -> type(environment, (TypeElement) member);
      case CONSTRUCTOR, METHOD ->
          emit(
              member,
              member.getKind() == ElementKind.CONSTRUCTOR ? "constructor" : "method",
              Names.qualified(member),
              names.overload((ExecutableElement) member),
              executableSignature((ExecutableElement) member),
              owner);
      case FIELD, ENUM_CONSTANT ->
          emit(
              member,
              fieldKind((VariableElement) member),
              Names.qualified(member),
              null,
              fieldSignature((VariableElement) member),
              owner);
      default -> {
        if (Objects.equals(member.getKind().name(), "RECORD")) {
          type(environment, (TypeElement) member);
        }
      }
    }
  }

  private boolean explicit(final Element element) {
    return elements.getOrigin(element) == Elements.Origin.EXPLICIT;
  }

  private static boolean isPublic(final Element element) {
    return element.getModifiers().contains(Modifier.PUBLIC)
        || (element.getEnclosingElement() != null
            && element.getEnclosingElement().getKind() == ElementKind.INTERFACE);
  }

  private static String kindOf(final TypeElement element) {
    return switch (element.getKind()) {
      case INTERFACE -> "interface";
      case ENUM -> "enum";
      case ANNOTATION_TYPE -> "annotation";
      default -> Objects.equals(element.getKind().name(), "RECORD") ? "record" : "class";
    };
  }

  private static String fieldKind(final VariableElement element) {
    if (element.getKind() == ElementKind.ENUM_CONSTANT) {
      return "enum_constant";
    }
    return element.getModifiers().contains(Modifier.STATIC)
            && element.getModifiers().contains(Modifier.FINAL)
            && element.getConstantValue() != null
        ? "constant"
        : "field";
  }

  private void emit(
      final Element element,
      final String kind,
      final String qualified,
      final List<String> overload,
      final String signature,
      final TypeElement owner) {
    final TreePath path = trees.getPath(element);
    if (path == null) {
      return;
    }
    final CompilationUnitTree unit = path.getCompilationUnit();
    final String file =
        files.get(Paths.get(unit.getSourceFile().toUri()).toAbsolutePath().normalize());
    final SourcePositions positions = trees.getSourcePositions();
    final long position = positions.getStartPosition(unit, path.getLeaf());
    final long line = position < 0 ? 0 : unit.getLineMap().getLineNumber(position);
    if (file == null || line < 1) {
      reporter.print(
          Diagnostic.Kind.ERROR,
          "cannot locate "
              + qualified
              + " in the srcs manifest ("
              + unit.getSourceFile().getName()
              + ")");
      failed = true;
      return;
    }
    final Docs.Doc doc = docs.of(element);
    final List<ApiRecordWriter.Param> params = new ArrayList<>();
    ApiRecordWriter.Returns returns = null;
    if (element instanceof ExecutableElement executable) {
      params.addAll(parameters(executable, doc));
      returns = returnsOf(executable, doc);
    }
    symbols.add(
        ApiRecordWriter.Symbol.builder(qualified, kind, signature, doc.markdown(), file, (int) line)
            .withOverload(overload)
            .withParams(params)
            .withReturns(returns)
            .withMemberOf(memberOf(element, owner))
            .withImplements(implementsOf(element))
            .build());
  }

  private List<ApiRecordWriter.Param> parameters(
      final ExecutableElement executable, final Docs.Doc doc) {
    final List<ApiRecordWriter.Param> params = new ArrayList<>();
    for (final VariableElement parameter : executable.getParameters()) {
      final String name = parameter.getSimpleName().toString();
      params.add(
          new ApiRecordWriter.Param(
              name, names.type(parameter.asType()), doc.params.getOrDefault(name, "")));
    }
    return params;
  }

  private ApiRecordWriter.Returns returnsOf(
      final ExecutableElement executable, final Docs.Doc doc) {
    if (executable.getReturnType().getKind() == TypeKind.VOID
        || executable.getKind() != ElementKind.METHOD) {
      return null;
    }
    return new ApiRecordWriter.Returns(
        names.type(executable.getReturnType()), doc.returns == null ? "" : doc.returns);
  }

  private static String memberOf(final Element element, final TypeElement owner) {
    if (owner != null) {
      return Names.qualified(owner);
    }
    if (!(element instanceof TypeElement)) {
      return null;
    }
    final Element parent = element.getEnclosingElement();
    if (parent instanceof PackageElement pack && !pack.isUnnamed()) {
      return pack.getQualifiedName().toString();
    }
    return parent instanceof TypeElement ? Names.qualified(parent) : null;
  }

  private List<String> implementsOf(final Element element) {
    final List<String> implementsTypes = new ArrayList<>();
    if (element instanceof TypeElement type) {
      final TypeMirror superclass = type.getSuperclass();
      if (superclass.getKind() == TypeKind.DECLARED) {
        final String name = names.erasedQualified(superclass);
        if (!Objects.equals(name, "java.lang.Object")
            && !Objects.equals(name, "java.lang.Enum")
            && !Objects.equals(name, "java.lang.Record")) {
          implementsTypes.add(name);
        }
      }
      for (final TypeMirror face : type.getInterfaces()) {
        implementsTypes.add(names.erasedQualified(face));
      }
    }
    return implementsTypes;
  }

  private static String annotations(final Element element) {
    final StringBuilder out = new StringBuilder();
    for (final AnnotationMirror mirror : element.getAnnotationMirrors()) {
      final Element annotation = mirror.getAnnotationType().asElement();
      boolean documented = false;
      for (final AnnotationMirror meta : annotation.getAnnotationMirrors()) {
        if (((TypeElement) meta.getAnnotationType().asElement())
            .getQualifiedName()
            .contentEquals("java.lang.annotation.Documented")) {
          documented = true;
        }
      }
      if (documented) {
        out.append(annotationText(mirror)).append(' ');
      }
    }
    return out.toString();
  }

  private static String annotationText(final AnnotationMirror mirror) {
    final StringBuilder out =
        new StringBuilder("@").append(mirror.getAnnotationType().asElement().getSimpleName());
    final Map<? extends ExecutableElement, ? extends AnnotationValue> values =
        mirror.getElementValues();
    if (values.isEmpty()) {
      return out.toString();
    }
    final List<String> parts = new ArrayList<>();
    for (final Map.Entry<? extends ExecutableElement, ? extends AnnotationValue> entry :
        values.entrySet()) {
      final String name = entry.getKey().getSimpleName().toString();
      final String value = annotationValue(entry.getValue().getValue());
      parts.add(values.size() == 1 && Objects.equals(name, "value") ? value : name + "=" + value);
    }
    return out.append('(').append(String.join(", ", parts)).append(')').toString();
  }

  private static String annotationValue(final Object value) {
    if (value instanceof AnnotationMirror nested) {
      return annotationText(nested);
    }
    if (value instanceof VariableElement constant) {
      return ((TypeElement) constant.getEnclosingElement()).getQualifiedName()
          + "."
          + constant.getSimpleName();
    }
    if (value instanceof TypeMirror type) {
      return type + ".class";
    }
    if (value instanceof List<?> items) {
      final List<String> parts = new ArrayList<>();
      for (final Object item : items) {
        parts.add(annotationValue(((AnnotationValue) item).getValue()));
      }
      return "{" + String.join(", ", parts) + "}";
    }
    return literal(value);
  }

  private static String modifiers(
      final Element element, final List<String> allowed, final boolean inInterface) {
    final StringBuilder out = new StringBuilder();
    for (final String name : allowed) {
      for (final Modifier modifier : element.getModifiers()) {
        if (name.equals(modifier.toString())) {
          if (inInterface && (Objects.equals(name, "public") || Objects.equals(name, "abstract"))) {
            continue;
          }
          out.append(name).append(' ');
        }
      }
    }
    return out.toString();
  }

  private static List<String> allowedTypeModifiers(final ElementKind kind) {
    final List<String> allowed = new ArrayList<>(TYPE_MODIFIERS);
    if (kind == ElementKind.INTERFACE || kind == ElementKind.ANNOTATION_TYPE) {
      allowed.remove("abstract");
      allowed.remove("static");
    } else if (kind == ElementKind.ENUM || Objects.equals(kind.name(), "RECORD")) {
      allowed.remove("final");
      allowed.remove("abstract");
      allowed.remove("static");
    }
    return allowed;
  }

  private static String typeKeyword(final ElementKind kind) {
    return switch (kind) {
      case INTERFACE -> "interface";
      case ENUM -> "enum";
      case ANNOTATION_TYPE -> "@interface";
      default -> Objects.equals(kind.name(), "RECORD") ? "record" : "class";
    };
  }

  private String typeSignature(final TypeElement element) {
    final ElementKind kind = element.getKind();
    final boolean face = kind == ElementKind.INTERFACE || kind == ElementKind.ANNOTATION_TYPE;
    final boolean inInterface = false;
    final StringBuilder out = new StringBuilder(annotations(element));
    out.append(modifiers(element, allowedTypeModifiers(kind), inInterface));
    out.append(typeKeyword(kind)).append(' ').append(element.getSimpleName());
    out.append(names.typeParameters(element.getTypeParameters()));
    final TypeMirror superclass = element.getSuperclass();
    if (kind == ElementKind.CLASS
        && superclass.getKind() == TypeKind.DECLARED
        && !Objects.equals(names.type(superclass), "Object")) {
      out.append(" extends ").append(names.type(superclass));
    }
    final List<String> faces = new ArrayList<>();
    for (final TypeMirror mirror : element.getInterfaces()) {
      faces.add(names.type(mirror));
    }
    if (!faces.isEmpty() && kind != ElementKind.ANNOTATION_TYPE) {
      out.append(face ? " extends " : " implements ").append(String.join(", ", faces));
    }
    out.append(permittedClause(element));
    return out.toString();
  }

  private String permittedClause(final TypeElement element) {
    final List<String> permitted = new ArrayList<>();
    for (final TypeMirror mirror : permitted(element)) {
      permitted.add(names.type(mirror));
    }
    return permitted.isEmpty() ? "" : " permits " + String.join(", ", permitted);
  }

  private static List<TypeMirror> permitted(final TypeElement element) {
    final List<TypeMirror> permitted = new ArrayList<>();
    try {
      if (TypeElement.class.getMethod("getPermittedSubclasses").invoke(element)
          instanceof List<?> mirrors) {
        for (final Object mirror : mirrors) {
          permitted.add((TypeMirror) mirror);
        }
      }
    } catch (ReflectiveOperationException | RuntimeException error) {
      permitted.clear();
    }
    return permitted;
  }

  private String executableSignature(final ExecutableElement element) {
    final boolean inInterface = element.getEnclosingElement().getKind() == ElementKind.INTERFACE;
    final StringBuilder out = new StringBuilder(annotations(element));
    out.append(modifiers(element, MEMBER_MODIFIERS, inInterface));
    final String generics = names.typeParameters(element.getTypeParameters());
    if (!generics.isEmpty()) {
      out.append(generics).append(' ');
    }
    if (element.getKind() == ElementKind.METHOD) {
      out.append(names.type(element.getReturnType())).append(' ');
      out.append(element.getSimpleName());
    } else {
      out.append(element.getEnclosingElement().getSimpleName());
    }
    out.append('(').append(parameterList(element)).append(')');
    final List<String> thrown = new ArrayList<>();
    for (final TypeMirror mirror : element.getThrownTypes()) {
      thrown.add(names.type(mirror));
    }
    if (!thrown.isEmpty()) {
      out.append(" throws ").append(String.join(", ", thrown));
    }
    return out.toString();
  }

  private String parameterList(final ExecutableElement element) {
    final StringBuilder out = new StringBuilder();
    final List<? extends VariableElement> parameters = element.getParameters();
    for (int index = 0; index < parameters.size(); index++) {
      if (index > 0) {
        out.append(", ");
      }
      final TypeMirror type = parameters.get(index).asType();
      String printed = names.type(type);
      if (index == parameters.size() - 1 && element.isVarArgs() && printed.endsWith("[]")) {
        printed = printed.substring(0, printed.length() - 2) + "...";
      }
      out.append(printed).append(' ').append(parameters.get(index).getSimpleName());
    }
    return out.toString();
  }

  private String fieldSignature(final VariableElement element) {
    if (element.getKind() == ElementKind.ENUM_CONSTANT) {
      return annotations(element) + element.getSimpleName();
    }
    final boolean inInterface = element.getEnclosingElement().getKind() == ElementKind.INTERFACE;
    final StringBuilder out = new StringBuilder(annotations(element));
    out.append(
        modifiers(
            element,
            Arrays.asList("public", "protected", "static", "final", "transient", "volatile"),
            inInterface));
    out.append(names.type(element.asType())).append(' ').append(element.getSimpleName());
    final Object value = element.getConstantValue();
    if (value != null && Objects.equals(fieldKind(element), "constant")) {
      out.append(" = ").append(literal(value));
    }
    return out.toString();
  }

  private static String literal(final Object value) {
    if (value instanceof String string) {
      return stringLiteral(string);
    }
    if (value instanceof Character ch) {
      return ch == '\'' || ch == '\\'
          ? "'\\" + ch + "'"
          : ch < 0x20 ? String.format(Locale.ROOT, "'\\u%04x'", (int) ch) : "'" + ch + "'";
    }
    if (value instanceof Long) {
      return value + "L";
    }
    if (value instanceof Float) {
      return value + "f";
    }
    return value.toString();
  }

  private static String stringLiteral(final String value) {
    final StringBuilder out = new StringBuilder("\"");
    for (int index = 0; index < value.length(); index++) {
      final char ch = value.charAt(index);
      if (ch == '"' || ch == '\\') {
        out.append('\\').append(ch);
      } else if (ch == '\n') {
        out.append("\\n");
      } else if (ch == '\r') {
        out.append("\\r");
      } else if (ch == '\t') {
        out.append("\\t");
      } else if (ch < 0x20) {
        out.append(String.format(Locale.ROOT, "\\u%04x", (int) ch));
      } else {
        out.append(ch);
      }
    }
    return out.append('"').toString();
  }

  /** A doclet option that takes one path. */
  private static final class PathOption implements Option {
    private final String name;
    private final Consumer<Path> sink;

    PathOption(final String name, final Consumer<Path> sink) {
      this.name = name;
      this.sink = sink;
    }

    @Override
    public int getArgumentCount() {
      return 1;
    }

    @Override
    public String getDescription() {
      return "a path written or read by the dx documentation adapter";
    }

    @Override
    public Kind getKind() {
      return Kind.OTHER;
    }

    @Override
    public List<String> getNames() {
      return List.of(name);
    }

    @Override
    public String getParameters() {
      return "<path>";
    }

    @Override
    public boolean process(final String option, final List<String> arguments) {
      sink.accept(Paths.get(arguments.get(0)));
      return true;
    }
  }
}
