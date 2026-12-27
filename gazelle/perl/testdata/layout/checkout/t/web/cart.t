use strict;
use warnings;
use FindBin;
use lib "$FindBin::Bin/lib";
use Test::More tests => 1;
use Shop::Prices;

is(Shop::Prices::first(), 1);
