program runfiles_main
    use runfiles_lookup, only: resolve

    implicit none (type, external)

    character(len=4096) :: rpath, path, line
    character(len=256)  :: message
    integer             :: length, status, channel, ios

    call get_command_argument(1, rpath, length, status)
    if (status /= 0) error stop "missing runfiles path"
    path = resolve(rpath)

    open (newunit=channel, file=trim(path), status="old", action="read")
    copy: do
        read (channel, "(a)", iostat=ios, iomsg=message) line
        if (ios /= 0) exit copy
        print "(a)", trim(line)
    end do copy
    close (channel)
end program runfiles_main
