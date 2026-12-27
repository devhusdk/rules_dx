package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English    qw(-no_match_vars);
use Test2::API qw(intercept);
use Test::More;

sub fail_in_child {
    my $child = fork // die "cannot fork: $OS_ERROR\n";
    if ( $child == 0 ) {
        fail('a test that intercept catches');
        exit 0;
    }
    waitpid( $child, 0 ) == $child or die "cannot wait: $OS_ERROR\n";
    return $CHILD_ERROR;
}

my @statuses;
intercept {
    push @statuses, fail_in_child();
    subtest 'a subtest that intercept catches' => sub {
        push @statuses, fail_in_child();
        pass('the main process');
    };
};
is_deeply( \@statuses, [ 0, 0 ], 'both children exit with 0' );
done_testing();

1;
