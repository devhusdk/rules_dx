module dirty

    implicit none (type, external)
    private
    public :: answer

contains

    function answer() result(value)
        integer :: value

        value = undeclared_name

    end function answer

end module dirty
