package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use Test::More tests => 1;
use DxFallback;

is( $DxFallback::COMPILED, 0,
    'the fallback runs when the C code is not compiled' );

1;
