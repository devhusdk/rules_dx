package dx.quality.host;

/** Thrown where a hosted tool calls {@link System#exit}, so the tool ends and the host lives on. */
public final class ExitCall extends Exception {
  private static final long serialVersionUID = 1L;

  /** The exit code the tool gave. */
  private final int status;

  private ExitCall(final int status) {
    super("exit " + status);
    this.status = status;
  }

  /** Stands in for {@link System#exit} in every class of a jar {@link ToolJars} wrote. */
  public static void throwExit(final int status) throws ExitCall {
    throw new ExitCall(status);
  }

  int code() {
    return status;
  }
}
