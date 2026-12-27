package Devel::DxLcov;

use strict;
use warnings FATAL => 'all';
use English qw(-no_match_vars);

our $VERSION = '1.0';

my %hits;
my $owner;

BEGIN {
    $owner      = $PID;
    $DB::single = 1;
}

sub DB::DB {
    my ( undef, $file, $line ) = caller;
    _drop_inherited();
    $hits{$file}{$line}++;
    return;
}

# Why: a forked child starts with the counts of its parent, and the parent reports those itself.
sub _drop_inherited {
    if ( $owner != $PID ) {
        %hits  = ();
        $owner = $PID;
    }
    return;
}

sub _manifest {
    my $path = $ENV{COVERAGE_MANIFEST};
    return if !defined $path;
    open my $fh, '<', $path or return;
    my %paths;
    while ( my $line = <$fh> ) {
        $line =~ s/\s+\z//smx;
        if ( length $line ) {
            $paths{$line} = 1;
        }
    }
    close $fh or return;
    return \%paths;
}

sub _owned_path {
    my ( $file, $paths ) = @_;
    ( my $path = $file ) =~ tr{\\}{/};
    $path =~ s{\A[.]/}{}smx;
    while ( !$paths->{$path} ) {
        return if $path !~ s{\A[^/]*/}{}smx;
    }
    return $path;
}

sub _record {
    my ( $file, $path ) = @_;
    my @source = @{ *{ $main::{"_<$file"} }{ARRAY} };
    my $counts = $hits{$file};
    my %lines  = map { $_ => 0 } grep { _runs( $source[$_] ) } 1 .. $#source;
    @lines{ keys %{$counts} } = values %{$counts};
    my @rows = map  {"DA:$_,$lines{$_}"} sort { $a <=> $b } keys %lines;
    my $hit  = grep { $lines{$_} > 0 } keys %lines;
    return join "\n", "SF:$path", @rows, 'LF:' . scalar(@rows), "LH:$hit",
        'end_of_record', q{};
}

sub _runs {
    my ($value) = @_;
    no warnings 'numeric';
    return defined $value && $value != 0;
}

sub write_report {
    my $dir   = $ENV{COVERAGE_DIR};
    my $paths = _manifest();
    return if !defined $dir || !defined $paths;
    my $report = q{};
    for my $file ( sort keys %hits ) {
        my $path = _owned_path( $file, $paths );
        if ( defined $path ) {
            $report .= _record( $file, $path );
        }
    }
    return if !length $report;
    open my $fh, '>', "$dir/perl.$PID.dat" or return;
    print {$fh} $report or return;
    close $fh           or return;
    return 1;
}

END {
    $DB::single = 0;
    _drop_inherited();
    write_report();
}

1;
