package Beside;

use strict;
use warnings FATAL => 'all';
use English        qw(-no_match_vars);
use File::Basename qw(dirname);

our $VERSION = '0.1.0';

sub word {
    my $path = dirname(__FILE__) . '/Beside/word.txt';
    open my $fh, '<', $path or die "Beside: cannot open $path: $OS_ERROR\n";
    my $line = <$fh>;
    close $fh or die "Beside: cannot close $path: $OS_ERROR\n";
    chomp $line;
    return $line;
}

1;
