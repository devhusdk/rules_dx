package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);
use Test::More;

fail('a test before exec');
exec $EXECUTABLE_NAME, '-e', 'exit 0'
    or die "cannot exec: $OS_ERROR\n";

1;
