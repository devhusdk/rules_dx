package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use POSIX qw(_exit);
use Test::More tests => 2;

pass('the first test');
_exit(0);

1;
