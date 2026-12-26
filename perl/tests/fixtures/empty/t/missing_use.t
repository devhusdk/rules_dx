package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

if ( defined &POSIX::floor ) {
    die "POSIX is loaded without a use statement\n";
}

1;
