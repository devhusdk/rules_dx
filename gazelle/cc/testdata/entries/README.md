# Entry naming and package-level generation

Verifies a `main.cc` source without a `main` definition stays an ordinary
library source and gets no `cc_binary`, and `helper_test.cc` is test-owned
and never enters the library.
