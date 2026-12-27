package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use Test::More tests => 1;
use Beside;

is( Beside::word(),
    'read from the file beside the module',
    'a module reads the file beside it'
);

1;
