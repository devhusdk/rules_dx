package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

sub greet {
    my ($name) = @_;
    return "hello $name";
}

print greet('world'), "\n" or die "write: $OS_ERROR\n";

1;
