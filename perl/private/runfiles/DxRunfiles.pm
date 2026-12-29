package DxRunfiles;

use strict;
use warnings FATAL => 'all';
no warnings 'once';

use Config;

our $VERSION = '1.0';

my ( $root, %top_names, $abs_path );

my $ABSOLUTE = qr{\A(?:[[:alpha:]]:)?[/\\]}smx;

sub _slashed {
    my ($path) = @_;
    if ( $Config{osname} eq 'MSWin32' ) {
        $path =~ tr{\\}{/};
    }
    return $path;
}

# Why: without XS, Cwd::abs_path calls Cwd::fast_abs_path by name, which is one
# of the wrappers below.
sub _unwrapped {
    my ( $code, @args ) = @_;
    local $DxRunfiles::RESOLVING = 1;
    return $code->(@args);
}

sub runfile {
    my ($real) = @_;
    my $path = _slashed($real);
    return if index( $path, _slashed("$root/") ) == 0;
    my @parts = split m{/}smx, $path;
    for my $start ( 0 .. $#parts ) {
        next if !exists $top_names{ $parts[$start] };
        my $link   = join q{/}, $root, @parts[ $start .. $#parts ];
        my $target = _unwrapped( $abs_path, $link );
        return $link
            if defined $target && _slashed($target) eq $path;
    }
    return;
}

sub _readlink {
    my ($path) = @_;
    my $target = CORE::readlink $path;
    return $target if !defined $target || $target !~ $ABSOLUTE;
    my $real = _unwrapped( $abs_path, $target );
    my $kept = defined $real ? runfile($real) : undef;
    return $target if !defined $kept;
    return $kept eq $path ? undef : $kept;
}

sub _wrap_cwd {
    no warnings qw(redefine uninitialized);
    $abs_path = \&{ *Cwd::abs_path{CODE} };
    $root     = $abs_path->($root);
    for my $name (qw(abs_path fast_abs_path fast_realpath realpath)) {
        my $glob     = $Cwd::{$name};
        my $original = *{$glob}{CODE};
        *{$glob} = sub {
            return $original->(@_) if $DxRunfiles::RESOLVING;
            my $real = _unwrapped( $original, @_ );
            my $kept = defined $real ? runfile($real) : undef;
            return defined $kept ? $kept : $real;
        };
    }
    return;
}

sub _drop_from_library_path {
    my ($entry) = @_;
    for my $index ( reverse 0 .. $#INC ) {
        if ( $INC[$index] eq $entry ) {
            splice @INC, $index, 1;
        }
    }
    return;
}

sub _load_cwd {
    my ( $hook, $file ) = @_;
    return if $file ne 'Cwd.pm';
    _drop_from_library_path($hook);
    require Cwd;
    _wrap_cwd();
    return \'1;';
}

sub _preload_in_child_perls {
    my ($dir) = @_;
    my $path  = $dir  =~ $ABSOLUTE ? $dir : "$root/$dir";
    my $kept  = $path =~ /\s/smx   ? q{}  : "-I$path -MDxRunfiles";
    $ENV{PERL5OPT} =~ s{-I\Q$dir\E\s-MDxRunfiles}{$kept}smx;
    if ( defined $ENV{PERL5LIB} ) {
        my $entry = qr/[^\Q$Config{path_sep}\E]+/smx;
        $ENV{PERL5LIB} =~ s{($entry)}{ -d "$root/$1" ? "$root/$1" : $1 }gesmx;
    }
    return;
}

sub _find_runfiles {
    my ( $sources, $workspace ) = @ENV{qw(TEST_SRCDIR TEST_WORKSPACE)};
    return if !defined $sources || !defined $workspace;
    $root = "$sources/$workspace";
    opendir my $dir, $root or return;
    %top_names = map { $_ => 1 } grep { !/\A[.][.]?\z/smx } readdir $dir;
    closedir $dir or return;
    return 1;
}

sub _install {
    ( my $dir = $INC{'DxRunfiles.pm'} ) =~ s{/DxRunfiles[.]pm\z}{}smx;
    _drop_from_library_path($dir);
    _find_runfiles() or return;
    _preload_in_child_perls($dir);
    return if exists $ENV{BUILD_WORKSPACE_DIRECTORY};
    *FindBin::readlink = \&_readlink;
    if ( $INC{'Cwd.pm'} ) {
        _wrap_cwd();
    }
    else {
        unshift @INC, \&_load_cwd;
    }
    return;
}

_install();

1;
