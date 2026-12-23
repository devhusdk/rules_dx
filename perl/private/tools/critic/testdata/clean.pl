package main;
use strict;
use warnings FATAL => 'all';

our $VERSION = '1.0';

my $name = 'world';
my $text = <<"END";
hello $name
END
my @words = qw(a b c);
my $re = qr/a+b/xms;
print $text, "@words" =~ $re ? "ok\n" : "no\n" or die "print failed\n";

1;
