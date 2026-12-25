package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use POSIX qw(_exit);
use Test::More;

subtest 'a subtest that ends the script' => sub {
    plan tests => 1;
    pass('the only test');
    _exit(0);
};
fail('a test that never runs');
done_testing();

1;
