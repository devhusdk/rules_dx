package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English  qw(-no_match_vars);
use JSON::PP qw(decode_json);
use Test::More tests => 5;

my $dir = $ENV{TEST_TMPDIR} // die "TEST_TMPDIR is not set\n";
local $ENV{TEST_UNDECLARED_OUTPUTS_DIR} = $dir;
use DxBench qw(run_benchmarks);

sub slurp {
    my ($path) = @_;
    open my $fh, '<', $path or die "open $path: $OS_ERROR\n";
    local $INPUT_RECORD_SEPARATOR = undef;
    my $content = <$fh>;
    close $fh or die "close $path: $OS_ERROR\n";
    return $content;
}

my $runs  = 0;
my @cases = ( noop       => sub { $runs++ } );
my %opts  = ( iterations => 2, rounds => 2 );
is( run_benchmarks( [@cases], %opts ), 1, 'one case' );
is( $runs,                             1, 'one run without DX_BENCH' );
{
    local $ENV{DX_BENCH} = '1';
    run_benchmarks( [@cases], %opts );
}
cmp_ok( $runs, q{>}, 2, 'more runs with DX_BENCH' );
my $doc = decode_json( slurp("$dir/dx-bench.json") );
is( $doc->{schema},           'dx-bench/v1', 'schema' );
is( $doc->{results}[0]{name}, 'noop',        'name' );

1;
