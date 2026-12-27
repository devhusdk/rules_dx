@0xb3f1c9a27d5e4a10;

struct Order {
  # A customer order.

  id @0 :Text;
  # The order id.

  status @1 :Status = open;

  enum Status {
    # Where an order is in its life.

    open @0;
    # Not paid yet.

    shipped @1;
  }
}

interface Orders {
  # The order desk.

  find @0 (id :Text) -> (order :Order);
  # Looks an order up.
}
