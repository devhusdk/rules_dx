package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use DxBench qw(run_benchmarks);

use constant MAX_NUMBER => 1000;

my @numbers = ( 1 .. MAX_NUMBER );

run_benchmarks(
    [
        sum_loop => sub {
            my $total = 0;
            for my $number (@numbers) {
                $total += $number;
            }
            return $total;
        },
        sum_join => sub { return length join q{+}, @numbers },
    ],
    iterations => 20,
    rounds     => 3,
);

1;
