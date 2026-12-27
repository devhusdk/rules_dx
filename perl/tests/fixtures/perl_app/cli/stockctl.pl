package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English qw(-no_match_vars);

use Inventory::Item;
use Inventory::Ledger;
use Report;

use constant DEFAULT_LIMIT => 60;
use constant MAX_ADD_WORDS => 3;

binmode STDOUT, ':encoding(UTF-8)' or die "binmode: $OS_ERROR\n";
binmode STDERR, ':encoding(UTF-8)' or die "binmode: $OS_ERROR\n";

sub run {
    my (@commands) = @_;
    my $ledger = Inventory::Ledger->new( limit => $ENV{STOCK_LIMIT}
            // DEFAULT_LIMIT );
    my $table = Report::units_table();
    for my $command (@commands) {
        my @words = split q{ }, $command;
        my $verb  = shift(@words) // q{};
        if ( $verb eq 'add' && ( @words == 2 || @words == MAX_ADD_WORDS ) ) {
            my $name  = pop @words;
            my $units = Report::quantity( $table, @words );
            print $ledger->add(
                Inventory::Item->new( name => $name, units => $units ) ), "\n"
                or die "write: $OS_ERROR\n";
        }
        elsif ( $verb eq 'count' && @words == 1 ) {
            print $ledger->count( $words[0] ), "\n"
                or die "write: $OS_ERROR\n";
        }
        else {
            die "error: unknown command: $command\n";
        }
    }
    print Report::render( $ledger->snapshot ) or die "write: $OS_ERROR\n";
    return 0;
}

sub main {
    my @args = @ARGV;
    for my $arg (@args) {
        utf8::decode($arg);
    }
    my $code = eval { run(@args) };
    if ( !defined $code ) {
        print {*STDERR} $EVAL_ERROR or die "write: $OS_ERROR\n";
        return 1;
    }
    return $code;
}

if ( !caller ) {
    exit main();
}

1;
