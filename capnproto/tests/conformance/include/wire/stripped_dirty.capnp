@0xd1a5c0f3e2b4a614;

using Amount = import "/wire/amount.capnp";

struct Invoice {
  total @0 :Amount.Amount;
  tax @1 :Amount.Missing;
}
