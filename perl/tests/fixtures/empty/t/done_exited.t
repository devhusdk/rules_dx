package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use POSIX qw(_exit);
use Test::More tests => 1;

pass('the only test');
_exit(0);

1;
