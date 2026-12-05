package main;

use strict;
use warnings;

use DxProbe;

printf "perl %s at %s\n", DxProbe::version(), DxProbe::interpreter();

1;
