package Greet;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

sub greet {
    my ($name) = @_;
    return "hello $name";
}

1;
