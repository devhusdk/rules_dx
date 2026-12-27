package Inventory::Item;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

sub new {
    my ( $class, %args ) = @_;
    my $name  = $args{name}  // q{};
    my $units = $args{units} // q{};
    die "error: an item needs a name\n" if $name eq q{};
    die "error: $name needs a positive whole number of units\n"
        if $units !~ /\A[1-9]\d*\z/amsx;
    return bless { name => $name, units => 0 + $units }, $class;
}

sub name {
    my ($self) = @_;
    return $self->{name};
}

sub units {
    my ($self) = @_;
    return $self->{units};
}

1;
