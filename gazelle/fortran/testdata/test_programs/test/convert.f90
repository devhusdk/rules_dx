program convert
  implicit none
  character(len=80) :: line
  integer :: stat
  do
    read (*, "(a)", iostat=stat) line
    if (stat /= 0) exit
    print "(a)", trim(line)
  end do
end program convert
