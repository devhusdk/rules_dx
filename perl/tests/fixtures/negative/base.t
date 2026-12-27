package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use Test::More tests => 1;
use Base;

use constant WANT => 42;

is( Base::value(), WANT, 'base' );

1;
