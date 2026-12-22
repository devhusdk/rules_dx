      module fixed
      implicit none (type, external)
      private
      public :: fixed_answer
      contains
      integer function fixed_answer() result(answer)
      answer = 2
      end function fixed_answer
      end module fixed
