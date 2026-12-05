package main;

use strict;
use warnings;
use English qw(-no_match_vars);

use Greet;

print Greet::greet('world'), "\n" or die "write: $OS_ERROR\n";

1;
