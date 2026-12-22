package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Greet;

print Greet::greet('world'), "\n" or die "write: $OS_ERROR\n";

1;
