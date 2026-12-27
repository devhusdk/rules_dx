package main;

use strict;
use warnings FATAL => 'all';

our $VERSION = '0.01';

use English   qw(-no_match_vars);
use JSON::PP  ();
use Pod::Text ();

use constant KEEP_TRAILING => -1;
use constant OWN_FIELDS    => 3;
use constant RENDER_WIDTH  => 100;

my $identifier = qr{[[:alpha:]_]\w*}msx;

sub parse_args {
    my (@words) = @_;
    my %arg;
    while (@words) {
        my $flag = shift @words;
        if ( $flag !~ /\A--(?:own|out)\z/msx ) {
            die "pod_dump: unknown argument '$flag'\n";
        }
        if ( !@words ) {
            die "pod_dump: $flag needs a value\n";
        }
        $arg{$flag} = shift @words;
    }
    if ( !$arg{'--own'} || !$arg{'--out'} ) {
        die "pod_dump: --own and --out are required\n";
    }
    return @arg{qw(--own --out)};
}

sub slurp {
    my ($path) = @_;
    open my $fh, '<:raw', $path
        or die "pod_dump: cannot read $path: $OS_ERROR\n";
    local $INPUT_RECORD_SEPARATOR = undef;
    my $text = <$fh>;
    close $fh or die "pod_dump: cannot read $path: $OS_ERROR\n";
    $text =~ s/\r\n/\n/gmsx;
    return $text;
}

sub spew {
    my ( $path, $text ) = @_;
    open my $fh, '>:raw', $path
        or die "pod_dump: cannot write $path: $OS_ERROR\n";
    print {$fh} $text or die "pod_dump: cannot write $path: $OS_ERROR\n";
    close $fh         or die "pod_dump: cannot write $path: $OS_ERROR\n";
    return;
}

sub render {
    my ($body) = @_;
    if ( $body !~ /\S/msx ) {
        return q{};
    }
    my $text   = q{};
    my $parser = Pod::Text->new( width => RENDER_WIDTH, indent => 0 );
    $parser->output_string( \$text );
    $parser->parse_string_document("=pod\n\n$body\n\n=cut\n");
    $text =~ s/\s+\z//msx;
    return $text;
}

sub split_pod {
    my ($text) = @_;
    my ( @pod, @code );
    my $in_pod = 0;
    my $number = 0;
    for my $line ( split /\n/msx, $text, KEEP_TRAILING ) {
        $number++;
        if ( $line =~ /\A=cut\b/msx ) {
            $in_pod = 0;
            next;
        }
        if ( $line =~ /\A=[[:alpha:]]/msx ) {
            $in_pod = 1;
        }
        if ($in_pod) {
            push @pod, $line;
        }
        else {
            push @code, [ $number, $line ];
        }
    }
    return ( \@pod, \@code );
}

sub pod_sections {
    my ($pod) = @_;
    my ( @sections, %seen );
    for my $line ( @{$pod} ) {
        if ( $line =~ /\A=(?:head[1-4]|item)\s+(.*?)\s*\z/msx ) {
            push @sections, { heading => $1, lines => [] };
        }
        elsif (@sections) {
            push @{ $sections[-1]{lines} }, $line;
        }
    }
    return map {
        { heading => $_->{heading}, body => join "\n", @{ $_->{lines} } }
        }
        grep { !$seen{ $_->{heading} }++ } @sections;
}

sub heading_name {
    my ($heading) = @_;
    $heading =~ s/[[:upper:]]<([^<>]*)>/$1/gmsx;
    $heading =~ s/\A[*]\s*//msx;
    if ( $heading =~ /\s-\s/msx ) {
        return q{};
    }
    if ( $heading =~ /(\w+)\s*(?:[(].*)?\z/msx ) {
        return $1;
    }
    return q{};
}

sub sub_docs {
    my (@sections) = @_;
    my %docs;
    for my $section (@sections) {
        my $name = heading_name( $section->{heading} );
        if ( length $name ) {
            $docs{$name} //= $section->{body};
        }
    }
    return \%docs;
}

sub package_doc {
    my (@sections) = @_;
    return join "\n\n", map { $_->{body} }
        grep { $_->{heading} eq 'NAME' || $_->{heading} eq 'DESCRIPTION' }
        @sections;
}

sub package_object {
    my ( $name, $doc ) = @_;
    return {
        type       => 'package',
        path       => $name,
        name       => $name,
        namespace  => q{},
        signature  => "package $name",
        docstring  => render($doc),
        visibility => 'public',
    };
}

sub sub_object {
    my ( $package, $name, $prototype, $doc ) = @_;
    return {
        type       => 'sub',
        path       => "${package}::$name",
        name       => $name,
        namespace  => $package,
        signature  => "sub $name$prototype",
        docstring  => render($doc),
        visibility => $name =~ /\A_/msx ? 'private' : 'public',
    };
}

sub file_objects {
    my ( $path, $repo, $generated ) = @_;
    my ( $pod, $code ) = split_pod( slurp($path) );
    my @sections = pod_sections($pod);
    my $docs     = sub_docs(@sections);
    my $package  = q{};
    my @objects;
    for my $entry ( @{$code} ) {
        my ( $number, $line ) = @{$entry};
        my $object;
        if ( $line =~ /\A__(?:END|DATA)__\b/msx ) {
            last;
        }
        if ( $line
            =~ /\A\s*package\s+($identifier(?:::\w+)*)\s*(?:[;{]|\z)/msx )
        {
            $package = $1;
            $object  = package_object( $package, package_doc(@sections) );
        }
        elsif ( length $package
            && $line
            =~ /\A\s*sub\s+($identifier)\s*([(][^)]*[)])?\s*(?:[{;]|\z)/msx )
        {
            my ( $name, $prototype ) = ( $1, $2 // q{} );
            $object = sub_object( $package, $name, $prototype,
                $docs->{$name} // q{} );
        }
        else {
            next;
        }
        $object->{file}      = $repo;
        $object->{generated} = $generated ? JSON::PP::true : JSON::PP::false;
        $object->{line}      = $number;
        push @objects, $object;
    }
    return @objects;
}

my ( $own, $out ) = parse_args(@ARGV);
my @files
    = map { [ split /\t/msx, $_, OWN_FIELDS ] } grep {/\S/msx} split /\n/msx,
    slurp($own);
my $json = JSON::PP->new->canonical->utf8;
$json->pretty;
spew(
    $out,
    $json->encode(
        {   format  => 1,
            perl    => ( sprintf '%vd', $PERL_VERSION ),
            objects => [ map { file_objects( @{$_} ) } @files ],
        }
    )
);

1;
