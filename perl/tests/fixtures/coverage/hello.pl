use strict;
use warnings FATAL => 'all';

sub greet {
    my ($name) = @_;
    return "hello $name";
}

print greet('world'), "\n";
