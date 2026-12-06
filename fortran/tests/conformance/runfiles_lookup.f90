module runfiles_lookup
    implicit none (type, external)
    private

    public :: resolve

contains

    function resolve(runfile) result(path)
        character(len=*), intent(in) :: runfile
        character(len=4096)          :: path
        character(len=4096)          :: dir
        integer                      :: length, status

        call get_environment_variable("RUNFILES_DIR", dir, length, status)
        if (status == 0 .and. length > 0) then
            path = trim(dir) // "/" // trim(runfile)
        else
            path = lookup_manifest(runfile)
        end if
    end function resolve

    function lookup_manifest(runfile) result(path)
        character(len=*), intent(in) :: runfile
        character(len=4096)          :: path
        character(len=4096)          :: manifest, line
        character(len=256)           :: message
        integer                      :: length, status, channel, ios

        call get_environment_variable("RUNFILES_MANIFEST_FILE", manifest, length, status)
        if (status /= 0) error stop "no runfiles"
        path = ""
        open (newunit=channel, file=trim(manifest), status="old", action="read")
        scan: do
            read (channel, "(a)", iostat=ios, iomsg=message) line
            if (ios /= 0) exit scan
            if (index(line, trim(runfile) // " ") == 1) then
                path = adjustl(line(len_trim(runfile) + 2:))
                length = len_trim(path)
                if (length > 0 .and. path(length:length) == achar(13)) path(length:length) = " "
                exit scan
            end if
        end do scan
        close (channel)
        if (len_trim(path) == 0) error stop "runfile not in manifest"
    end function lookup_manifest

end module runfiles_lookup
