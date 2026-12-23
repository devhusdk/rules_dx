#!/usr/bin/env perl
use strict;
use warnings FATAL => 'all';

BEGIN {
    $ENV{PERL_PARAMS_UTIL_PP} = 1;
    require Clone::PP;
    {
        no warnings 'once';
        *Clone::clone = \&Clone::PP::clone;
        $Clone::VERSION = '0.46';
    }
    $INC{'Clone.pm'} = __FILE__;
}

use Perl::Critic::Command qw< run >;

exit run();
