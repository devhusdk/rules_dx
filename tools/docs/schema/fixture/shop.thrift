namespace java dev.dx.shop

/** Where an order is in its life. */
enum Status {
  /** Not paid yet. */
  OPEN = 1,
  SHIPPED = 2,
}

/** A customer order. */
struct Order {
  /** The order id. */
  1: required string id,
  2: optional list<string> tags = [],
  3: Status status = Status.OPEN,
}

/** Raised when an order id is unknown. */
exception NoSuchOrder {
  1: string id,
}

/** The order desk. */
service Orders {
  /** Looks an order up. */
  Order find(
    /** Which order. */
    1: string id,
  ) throws (1: NoSuchOrder missing),
}
