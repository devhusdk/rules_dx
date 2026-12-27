package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English  qw(-no_match_vars);
use JSON::PP qw(decode_json);
use Test::More tests => 3;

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

is( run_benchmarks( [ noop => sub {1} ], iterations => 2, rounds => 2 ),
    1, 'one case' );
my $doc = decode_json( slurp("$dir/dx-bench.json") );
is( $doc->{schema},           'dx-bench/v1', 'schema' );
is( $doc->{results}[0]{name}, 'noop',        'name' );

1;
