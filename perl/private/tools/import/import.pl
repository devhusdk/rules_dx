#!/usr/bin/env perl
use strict;
use warnings FATAL => 'all';

use Carp     qw(croak);
use English  qw(-no_match_vars);
use JSON::PP ();

our $VERSION = '1.0.0';

my ( $file, $out ) = @ARGV;
my %inside = ( phase => 'runtime' );
my @packages;
my @unmoved;

sub line {
    my $depth = 0;
    while ( my @frame = caller $depth ) {
        return $frame[2] + 0 if $frame[1] eq $file;
        $depth++;
    }
    return;
}

sub leave {
    my ( $what, $next ) = @_;
    push @unmoved, { line => line(), what => $what, next => $next };
    return;
}

sub version_text {
    my ($version) = @_;
    return q{} if !defined $version;
    if ( ref \$version eq 'VSTRING' ) {
        return sprintf 'v%vd', $version;
    }
    return "$version" eq '0' ? q{} : "$version";
}

sub need {
    my ( $in, $need, $name, @rest ) = @_;
    my $version = @rest % 2 ? shift @rest : undef;
    my %options = @rest;
    $version = version_text( $version // $options{version} );
    delete $options{version};
    my $what = length $version ? "$name $version" : $name;
    if ( $name eq 'perl' ) {
        return leave( $what, 'rules_dx runs the Perl that it pins' );
    }
    if ( defined $inside{feature} ) {
        return leave(
            "$what of the feature $inside{feature}",
            'list it without the feature, or leave it out'
        );
    }
    if (%options) {
        my $from = join ', ', map {"$_ $options{$_}"} sort keys %options;
        $from =~ s{//[^/@]*@}{//}gxms;
        return leave( "$what with $from", 'dx takes modules from CPAN only' );
    }
    push @packages,
        {
        name        => $name,
        requirement => $version,
        groups      => ["$in $need"],
        line        => line(),
        };
    return;
}

sub requires {
    my @asked = @_;
    return need( $inside{phase}, 'requires', @asked );
}

sub recommends {
    my @asked = @_;
    return need( $inside{phase}, 'recommends', @asked );
}

sub suggests {
    my @asked = @_;
    return need( $inside{phase}, 'suggests', @asked );
}

sub configure_requires {
    my @asked = @_;
    return need( 'configure', 'requires', @asked );
}

sub build_requires {
    my @asked = @_;
    return need( 'build', 'requires', @asked );
}

sub test_requires {
    my @asked = @_;
    return need( 'test', 'requires', @asked );
}

sub author_requires {
    my @asked = @_;
    return need( 'develop', 'requires', @asked );
}

sub conflicts {
    my ( $name, $version ) = @_;
    return leave(
        join( q{ }, 'conflicts', $name, version_text($version) || () ),
        'dx picks the versions, so check this one by hand'
    );
}

sub mirror {
    my ($uri) = @_;
    $uri =~ s{//[^/@]*@}{//}xms;
    return leave( "mirror $uri", 'dx takes modules from CPAN only' );
}

sub block {
    my ( $key, $value, $body ) = @_;
    my $outer = $inside{$key};
    $inside{$key} = $value;
    $body->();
    $inside{$key} = $outer;
    return;
}

sub on {
    my ( $phase, $body ) = @_;
    return block( 'phase', $phase, $body );
}

sub feature {
    my ( $name, @rest ) = @_;
    return block( 'feature', $name, $rest[-1] );
}

sub osname { return $OSNAME }

if ( !-r $file ) {
    croak "$file: $OS_ERROR";
}
if ( !defined( do $file ) && $EVAL_ERROR ) {
    croak $EVAL_ERROR;
}

my $json = JSON::PP->new;
$json->canonical->utf8;
open my $handle, '>', $out or croak "$out: $OS_ERROR";
print {$handle}
    $json->encode( { packages => \@packages, unmoved => \@unmoved } )
    or croak "$out: $OS_ERROR";
close $handle or croak "$out: $OS_ERROR";
