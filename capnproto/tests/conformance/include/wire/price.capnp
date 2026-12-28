@0xd1a5c0f3e2b4a613;

using Amount = import "amount.capnp";
using Currency = import "/wire/currency.capnp";

struct Price {
  amount @0 :Amount.Amount;
  currency @1 :Currency.Currency;
}
