package billing;

/** Raised for input that is not a valid invoice list. */
public final class InvoiceException extends Exception {
  private static final long serialVersionUID = 1L;

  /** Creates an exception with a message. */
  public InvoiceException(final String message) {
    super(message);
  }

  /** Creates an exception with a message and cause. */
  public InvoiceException(final String message, final Throwable cause) {
    super(message, cause);
  }
}
