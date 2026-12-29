package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use File::Basename qw(dirname);
use File::Spec;
use Test::More;

sub slurp {
    my ($path) = @_;
    open my $fh, '<', $path or return q{};
    local $INPUT_RECORD_SEPARATOR = undef;
    my $text = <$fh>;
    close $fh or return q{};
    return $text;
}

if ( !$ENV{COVERAGE} ) {
    ok( !$INC{'Devel/DxLcov.pm'},
        'the collector stays unloaded outside coverage' );
    done_testing;
    exit 0;
}

sub run_covered {
    my ( $name, $pattern ) = @_;
    my $sf       = "perl/tests/fixtures/coverage/$name";
    my $dir      = "$ENV{TEST_TMPDIR}/$name.reports";
    my $manifest = "$ENV{TEST_TMPDIR}/$name.manifest";
    mkdir $dir or die "reports: $OS_ERROR\n";
    open my $fh, '>', $manifest or die "manifest: $OS_ERROR\n";
    print {$fh} "$sf\n" or die "manifest: $OS_ERROR\n";
    close $fh           or die "manifest: $OS_ERROR\n";

    my $script = File::Spec->rel2abs(
        File::Spec->catfile( dirname( dirname(__FILE__) ), $name ) );
    local $ENV{COVERAGE_MANIFEST} = $manifest;
    local $ENV{COVERAGE_DIR}      = $dir;
    is( system( $EXECUTABLE_NAME, $script ), 0, "$name passes" );
    my $lcov = join q{}, map { slurp($_) } glob "$dir/*.dat";
    like( $lcov, qr{^SF:\Q$sf\E$}msx,
        "LCOV names $name by its workspace path" );
    my @source = split /\n/msx, slurp($script);
    my %count;

    while ( $lcov =~ m{^DA:(\d+),(\d+)$}gmsx ) {
        my ( $line, $runs ) = ( $1, $2 );
        if ( $source[ $line - 1 ] =~ $pattern ) {
            $count{$1} += $runs;
        }
    }
    return \%count;
}

is_deeply(
    run_covered( 'hello.pl', qr{(return)}msx ),
    { return => 1 },
    'the greet body ran once'
);
is_deeply(
    run_covered( 'forks.pl', qr{note_run[(]'(\w+)}msx ),
    { before => 1, child => 1, parent => 1 },
    'each line counts once, before the fork, in the child and in the parent'
);
done_testing;

1;
