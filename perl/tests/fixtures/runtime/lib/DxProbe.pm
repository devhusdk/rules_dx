package DxProbe;

use strict;
use warnings FATAL => 'all';
use English qw(-no_match_vars);

our $VERSION = '0.1.0';

sub interpreter {
    return $EXECUTABLE_NAME;
}

sub version {
    return sprintf '%vd', $PERL_VERSION;
}

sub read_text {
    my ($path) = @_;
    open my $fh, '<', $path or die "DxProbe: cannot open $path: $OS_ERROR\n";
    my $content = do { local $INPUT_RECORD_SEPARATOR = undef; <$fh> };
    close $fh or die "DxProbe: cannot close $path: $OS_ERROR\n";
    return $content;
}

1;
