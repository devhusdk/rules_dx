package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

sub note_run { return 1 }

note_run('before');
my $pid = fork // die "fork: $OS_ERROR\n";
if ( !$pid ) {
    note_run('child');
    exit 0;
}
waitpid( $pid, 0 ) == $pid or die "waitpid: $OS_ERROR\n";
note_run('parent');
if ( $CHILD_ERROR != 0 ) {
    die "child: $CHILD_ERROR\n";
}

1;
