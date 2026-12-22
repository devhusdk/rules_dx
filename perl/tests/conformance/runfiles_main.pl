package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Runfiles;

sub slurp {
    my ($path) = @_;
    open my $fh, '<:raw', $path or die "cannot open $path: $OS_ERROR\n";
    local $INPUT_RECORD_SEPARATOR = undef;
    my $content = <$fh>;
    close $fh or die "cannot close $path: $OS_ERROR\n";
    return $content;
}

my $path = Runfiles->create()->rlocation( $ARGV[0] );
print slurp($path) or die "write: $OS_ERROR\n";

1;
