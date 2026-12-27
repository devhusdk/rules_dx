package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);
use POSIX   ();
use Test::More;

my $child = open( my $output, q{-|} ) // die "cannot fork: $OS_ERROR\n";
if ( $child == 0 ) {
    fail('a test in a child that open starts');
    POSIX::_exit(0);
}
my @lines = <$output>;
close $output or die "the child ended with $CHILD_ERROR\n";
pass('the main process');
done_testing();

1;
