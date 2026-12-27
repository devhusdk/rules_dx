package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use constant HASH_SEEDS => ( 10 .. 19 );
use JSON::PP ();
use Test::More;

my ( $driver, $source ) = @ARGV;

sub spew {
    my ( $path, $text ) = @_;
    open my $fh, '>', $path or die "$path: $OS_ERROR\n";
    print {$fh} $text or die "$path: $OS_ERROR\n";
    close $fh         or die "$path: $OS_ERROR\n";
    return $path;
}

sub package_doc {
    my ($seed) = @_;
    my $own = spew( "$ENV{TEST_TMPDIR}/own", "$source\tlib/Geometry.pm\t\n" );
    my $out = "$ENV{TEST_TMPDIR}/$seed.json";
    local $ENV{PERL_HASH_SEED}    = $seed;
    local $ENV{PERL_PERTURB_KEYS} = 0;
    my @command = (
        $EXECUTABLE_NAME, ( map {"-I$_"} @INC ),
        $driver, '--own', $own, '--out', $out
    );
    system(@command) == 0 or die "pod_dump failed with $CHILD_ERROR\n";
    open my $fh, '<', $out or die "$out: $OS_ERROR\n";
    local $INPUT_RECORD_SEPARATOR = undef;
    my $dump = JSON::PP->new->decode(<$fh>);
    close $fh or die "$out: $OS_ERROR\n";
    my ($package) = grep { $_->{type} eq 'package' } @{ $dump->{objects} };
    return $package->{docstring};
}

for my $seed (HASH_SEEDS) {
    is( package_doc($seed),
        "Geometry - Areas of simple shapes.\n\nMeasures rectangles.",
        "hash seed $seed keeps the sections in document order"
    );
}
done_testing;

1;
