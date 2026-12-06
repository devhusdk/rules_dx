package main;

use strict;
use warnings;

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Text::CSV;

if ( Text::CSV->can('new') ) {
    print "hello lock\n" or die "write: $OS_ERROR\n";
}

1;
