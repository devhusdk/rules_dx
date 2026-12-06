package Greet;

use strict;
use warnings;

our $VERSION = '0.01';

sub greet {
    my ($name) = @_;
    return "hello $name";
}

1;
