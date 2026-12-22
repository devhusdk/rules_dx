package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use DxProbe;

printf "perl %s at %s\n", DxProbe::version(), DxProbe::interpreter();

1;
