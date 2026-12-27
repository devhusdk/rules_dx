package Inventory::Ledger;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use constant DEFAULT_LIMIT => 60;

sub new {
    my ( $class, %args ) = @_;
    my $limit = $args{limit} // DEFAULT_LIMIT;
    die "error: the limit must be a positive whole number\n"
        if $limit !~ /\A[1-9]\d*\z/amsx;
    return bless { limit => 0 + $limit, stock => {} }, $class;
}

sub limit {
    my ($self) = @_;
    return $self->{limit};
}

sub add {
    my ( $self, $item ) = @_;
    my $total = $self->count( $item->name ) + $item->units;
    if ( $total > $self->{limit} ) {
        die q{error: }
            . $item->name
            . " would exceed the limit of $self->{limit}\n";
    }
    $self->{stock}{ $item->name } = $total;
    return $total;
}

sub count {
    my ( $self, $name ) = @_;
    return $self->{stock}{$name} // 0;
}

sub snapshot {
    my ($self) = @_;
    return map { [ $_, $self->{stock}{$_} ] } sort keys %{ $self->{stock} };
}

1;
