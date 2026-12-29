package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use Test::More tests => 1;
use DxNativeUser ();

is( DxNativeUser::sum(), '42', 'the C code of both distributions runs' );

1;
