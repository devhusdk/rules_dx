# Prints the sorted list of modules shipped with the running Perl, one per
# line. With --check <file>, diffs that list against <file> instead and exits
# non-zero on drift.
package main;

use strict;
use warnings;
use English qw(-no_match_vars);
use Module::CoreList;

sub modules {
    my $release = Module::CoreList->find_version($OLD_PERL_VERSION)
      or die "Module::CoreList does not know Perl $OLD_PERL_VERSION\n";
    my @names = sort keys %{$release};
    return @names;
}

sub lines {
    my @names = modules();
    return join q{}, map { "$_\n" } @names;
}

if ( @ARGV && $ARGV[0] eq '--check' ) {
    my %want;
    @want{ modules() } = ();
    open my $fh, '<', $ARGV[1] or die "open $ARGV[1]: $OS_ERROR\n";
    my %have;
    while ( my $line = <$fh> ) {
        chomp $line;
        $have{$line} = 1 if $line =~ /\S/;
    }
    close $fh or die "close $ARGV[1]: $OS_ERROR\n";
    my @missing = grep { !exists $have{$_} } sort keys %want;
    my @extra   = grep { !exists $want{$_} } sort keys %have;
    exit 0 unless @missing || @extra;
    warn
"corelist.txt drifted from Perl $OLD_PERL_VERSION; regenerate with: bazel run //gazelle/perl:corelist_dump > gazelle/perl/corelist.txt\n";
    warn "missing: $_\n" for @missing;
    warn "extra: $_\n"   for @extra;

    if ( my $out = $ENV{TEST_UNDECLARED_OUTPUTS_DIR} ) {
        open my $w, '>', "$out/corelist.txt" or die "write: $OS_ERROR\n";
        print {$w} lines() or die "write: $OS_ERROR\n";
        close $w or die "close: $OS_ERROR\n";
    }
    exit 1;
}

print lines() or die "write: $OS_ERROR\n";

1;
