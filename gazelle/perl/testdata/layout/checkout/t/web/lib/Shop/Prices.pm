package Shop::Prices;
use strict;
use warnings;
use Checkout;
use Shop::Rates;

sub first { return Checkout::total() * Shop::Rates::rate() }

1;
