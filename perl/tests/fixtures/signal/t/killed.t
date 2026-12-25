package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

print {*STDERR} "the script kills itself\n" or die "print: $OS_ERROR\n";
kill 'KILL', $PROCESS_ID;

1;
