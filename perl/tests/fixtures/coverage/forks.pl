use strict;
use warnings FATAL => 'all';
use English qw(-no_match_vars);

sub note_run { return 1 }

note_run('before');
my $pid = fork // die "fork: $OS_ERROR\n";
if ( !$pid ) {
    note_run('child');
    exit 0;
}
waitpid $pid, 0;
note_run('parent');
exit $CHILD_ERROR;
