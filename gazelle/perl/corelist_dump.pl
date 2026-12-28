package main;

use strict;
use warnings FATAL => 'all';
use English qw(-no_match_vars);
use Module::CoreList;

our $VERSION = '1.0';

sub modules {
    my $release = Module::CoreList->find_version($OLD_PERL_VERSION)
        or die "Module::CoreList does not know Perl $OLD_PERL_VERSION\n";
    my @names = sort keys %{$release};
    return @names;
}

sub write_list {
    my ($path) = @_;
    open my $out, '>:raw', $path or die "open $path: $OS_ERROR\n";
    print {$out} map {"$_\n"} modules() or die "write $path: $OS_ERROR\n";
    close $out                          or die "close $path: $OS_ERROR\n";
    return;
}

write_list( $ARGV[0] );

1;
