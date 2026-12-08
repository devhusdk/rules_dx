package dx.docs.jvm;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Optional;

/**
 * Writes the "jvm api v1" JSON that {@code jvm_convert} reads, for every JVM doc adapter.
 *
 * <p>The document has {@code format} 1, {@code language}, {@code tool}, {@code tool_version} and
 * {@code symbols}. Links inside docs are {@code [label](jvm:<qualified>[(T,...)])}, using the key
 * described on {@link Symbol#overload}.
 */
public final class ApiRecordWriter {
  /** One documented parameter. */
  public static final class Param {
    /** The parameter name. */
    public final String name;

    /** The erased type as written in the signature. */
    public final String type;

    /** The parameter's doc, or empty. */
    public final String doc;

    /** Creates a documented parameter. */
    public Param(final String name, final String type, final String doc) {
      this.name = name;
      this.type = type;
      this.doc = doc;
    }
  }

  /** The documented return value. */
  public static final class Returns {
    /** The return type as written in the signature. */
    public final String type;

    /** The return value's doc, or empty. */
    public final String doc;

    /** Creates a documented return value. */
    public Returns(final String type, final String doc) {
      this.type = type;
      this.doc = doc;
    }
  }

  /**
   * One public symbol. {@code overload}, {@code returns} and {@code memberOf} are null when absent.
   */
  public static final class Symbol {
    /**
     * The qualified name, which joins packages and types with {@code .}; nested types use {@code .}
     * too and a constructor is {@code pkg.Type.Type}.
     */
    public final String qualified;

    /**
     * The erased simple type names of the parameters, with arrays and varargs written {@code T[]},
     * or null. The reader joins them with {@code ,} and no spaces to form the key {@code
     * pkg.Type.name(int,String)}.
     */
    public final List<String> overload;

    /** The kind, such as class or method. */
    public final String kind;

    /** The signature as written in the source. */
    public final String signature;

    /** The Markdown doc. */
    public final String doc;

    /** The documented parameters, or null. */
    public final List<Param> params;

    /** The documented return value, or null. */
    public final Returns returns;

    /** The exact execution path of the source from the srcs manifest. */
    public final String file;

    /** The one-based source line. */
    public final int line;

    /** The qualified owner, or null. */
    public final String memberOf;

    /** The supertypes this type implements. */
    public final List<String> implementsTypes;

    /** The erased simple receiver type of a Kotlin extension property, or null. */
    public final String receiver;

    private Symbol(
        final String qualified,
        final List<String> overload,
        final String kind,
        final String signature,
        final String doc,
        final List<Param> params,
        final Returns returns,
        final String file,
        final int line,
        final String memberOf,
        final List<String> implementsTypes,
        final String receiver) {
      this.qualified = qualified;
      this.overload = overload;
      this.kind = kind;
      this.signature = signature;
      this.doc = doc;
      this.params = params;
      this.returns = returns;
      this.file = file;
      this.line = line;
      this.memberOf = memberOf;
      this.implementsTypes = implementsTypes;
      this.receiver = receiver;
    }

    /** Starts a symbol from the parts every symbol has. */
    public static Builder builder(
        final String qualified,
        final String kind,
        final String signature,
        final String doc,
        final String file,
        final int line) {
      return new Builder(qualified, kind, signature, doc, file, line);
    }
  }

  /** Collects the parts of one {@link Symbol}; a part never set stays absent. */
  public static final class Builder {
    /** The qualified name. */
    private final String qualified;

    /** The kind, such as class or method. */
    private final String kind;

    /** The signature as written in the source. */
    private final String signature;

    /** The Markdown doc. */
    private final String doc;

    /** The source file path. */
    private final String file;

    /** The one-based source line. */
    private final int line;

    /** The erased parameter types, or null. */
    private List<String> overload;

    /** The documented parameters, or null. */
    private List<Param> params;

    /** The documented return value, or null. */
    private Returns returns;

    /** The qualified owner, or null. */
    private String memberOf;

    /** The supertypes this type implements, or null. */
    private List<String> implementsTypes;

    /** The erased receiver type, or null. */
    private String receiver;

    private Builder(
        final String qualified,
        final String kind,
        final String signature,
        final String doc,
        final String file,
        final int line) {
      this.qualified = qualified;
      this.kind = kind;
      this.signature = signature;
      this.doc = doc;
      this.file = file;
      this.line = line;
    }

    /** Sets the erased parameter types of a constructor or method. */
    public Builder withOverload(final List<String> value) {
      overload = copy(value);
      return this;
    }

    /** Sets the documented parameters. */
    public Builder withParams(final List<Param> value) {
      params = copy(value);
      return this;
    }

    /** Sets the documented return value. */
    public Builder withReturns(final Returns value) {
      returns = value;
      return this;
    }

    /** Sets the qualified owner. */
    public Builder withMemberOf(final String value) {
      memberOf = value;
      return this;
    }

    /** Sets the supertypes this type implements. */
    public Builder withImplements(final List<String> value) {
      implementsTypes = copy(value);
      return this;
    }

    /** Sets the erased receiver type of a Kotlin extension property. */
    public Builder withReceiver(final String value) {
      receiver = value;
      return this;
    }

    /** Returns the symbol. */
    public Symbol build() {
      return new Symbol(
          qualified,
          overload,
          kind,
          signature,
          doc,
          params,
          returns,
          file,
          line,
          memberOf,
          implementsTypes,
          receiver);
    }

    private static <T> List<T> copy(final List<T> value) {
      return Optional.ofNullable(value).map(List::copyOf).orElse(null);
    }
  }

  private ApiRecordWriter() {}

  /** Renders one document with its symbols in a stable order. */
  public static String render(
      final String language,
      final String tool,
      final String toolVersion,
      final List<Symbol> symbols) {
    final List<Symbol> sorted = new ArrayList<>(symbols);
    sorted.sort(
        Comparator.comparing((Symbol symbol) -> symbol.qualified)
            .thenComparing((Symbol symbol) -> key(symbol.overload))
            .thenComparing((Symbol symbol) -> symbol.kind)
            .thenComparing((Symbol symbol) -> symbol.receiver == null ? "" : symbol.receiver));
    final StringBuilder out = new StringBuilder(256);
    out.append("{\"format\":1,\"language\":");
    JsonText.quote(out, language);
    out.append(",\"tool\":");
    JsonText.quote(out, tool);
    out.append(",\"tool_version\":");
    JsonText.quote(out, toolVersion);
    out.append(",\"symbols\":[");
    for (int index = 0; index < sorted.size(); index++) {
      if (index > 0) {
        out.append(',');
      }
      symbol(out, sorted.get(index));
    }
    out.append("]}\n");
    return out.toString();
  }

  /** Writes the document to a temporary sibling and renames it into place on success. */
  public static void write(
      final Path out,
      final String language,
      final String tool,
      final String toolVersion,
      final List<Symbol> symbols)
      throws IOException {
    final Path temp = out.resolveSibling(out.getFileName() + ".tmp");
    try {
      Files.writeString(temp, render(language, tool, toolVersion, symbols), StandardCharsets.UTF_8);
      Files.move(temp, out, StandardCopyOption.REPLACE_EXISTING);
    } finally {
      Files.deleteIfExists(temp);
    }
  }

  private static String key(final List<String> overload) {
    return overload == null ? "" : "(" + String.join(",", overload) + ")";
  }

  private static void symbol(final StringBuilder out, final Symbol symbol) {
    out.append("{\"qualified\":");
    JsonText.quote(out, symbol.qualified);
    if (symbol.overload != null) {
      out.append(",\"overload\":");
      JsonText.strings(out, symbol.overload);
    }
    if (symbol.receiver != null) {
      out.append(",\"receiver\":");
      JsonText.quote(out, symbol.receiver);
    }
    out.append(",\"kind\":");
    JsonText.quote(out, symbol.kind);
    out.append(",\"signature\":");
    JsonText.quote(out, symbol.signature);
    out.append(",\"doc\":");
    JsonText.quote(out, symbol.doc);
    if (present(symbol.params)) {
      writeParams(out, symbol.params);
    }
    if (symbol.returns != null) {
      writeReturns(out, symbol.returns);
    }
    out.append(",\"file\":");
    JsonText.quote(out, symbol.file);
    out.append(",\"line\":").append(symbol.line);
    if (symbol.memberOf != null) {
      out.append(",\"member_of\":");
      JsonText.quote(out, symbol.memberOf);
    }
    if (present(symbol.implementsTypes)) {
      out.append(",\"implements\":");
      JsonText.strings(out, symbol.implementsTypes);
    }
    out.append('}');
  }

  private static boolean present(final List<?> values) {
    return values != null && !values.isEmpty();
  }

  private static void writeParams(final StringBuilder out, final List<Param> params) {
    out.append(",\"params\":[");
    boolean first = true;
    for (final Param param : params) {
      if (!first) {
        out.append(',');
      }
      first = false;
      out.append("{\"name\":");
      JsonText.quote(out, param.name);
      out.append(",\"type\":");
      JsonText.quote(out, param.type);
      out.append(",\"doc\":");
      JsonText.quote(out, param.doc);
      out.append('}');
    }
    out.append(']');
  }

  private static void writeReturns(final StringBuilder out, final Returns returns) {
    out.append(",\"returns\":{\"type\":");
    JsonText.quote(out, returns.type);
    out.append(",\"doc\":");
    JsonText.quote(out, returns.doc);
    out.append('}');
  }
}
