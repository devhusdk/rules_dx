package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use File::Basename qw(dirname);
use File::Spec;
use Test::More;

plan tests => $ENV{COVERAGE} ? 3 : 1;

my $sf = 'perl/tests/fixtures/coverage/hello.pl';

sub slurp {
    my ($path) = @_;
    open my $fh, '<', $path or return q{};
    local $INPUT_RECORD_SEPARATOR = undef;
    my $text = <$fh>;
    close $fh or return q{};
    return $text;
}

if ( !$ENV{COVERAGE} ) {
    ok( !$INC{'Devel/DxLcov.pm'}, 'the collector stays unloaded outside coverage' );
    exit 0;
}

my $tmp      = $ENV{TEST_TMPDIR};
my $manifest = File::Spec->catfile( $tmp, 'manifest.txt' );
my $dir      = "$tmp/child";
mkdir $dir or die "child: $OS_ERROR\n";
open my $fh, '>', $manifest or die "manifest: $OS_ERROR\n";
print {$fh} "$sf\n" or die "manifest: $OS_ERROR\n";
close $fh or die "manifest: $OS_ERROR\n";

my $child =
  File::Spec->rel2abs( File::Spec->catfile( dirname(__FILE__), 'hello.pl' ) );
{
    local $ENV{COVERAGE_MANIFEST} = $manifest;
    local $ENV{COVERAGE_DIR}      = $dir;
    is( system( $EXECUTABLE_NAME, $child ), 0, 'the child run passes' );
}

my $lcov = join q{}, map { slurp($_) } glob "$dir/*.dat";
like( $lcov, qr{^SF:\Q$sf\E$}msx, 'LCOV names the script by its workspace path' );
like( $lcov, qr{^DA:6,1$}msx, 'the greet body ran once' );

1;
