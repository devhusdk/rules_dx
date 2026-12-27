#!/usr/bin/env perl
use strict;
use warnings FATAL => 'all';

use Clone::PP;

{
    no warnings 'once';
    *Clone::clone   = \&Clone::PP::clone;
    $Clone::VERSION = '0.46';
}
local $INC{'Clone.pm'}          = __FILE__;
local $ENV{PERL_PARAMS_UTIL_PP} = 1;

require Perl::Critic::Command;

exit Perl::Critic::Command::run();
