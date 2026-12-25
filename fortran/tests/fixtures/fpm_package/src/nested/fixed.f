      module fixed
      private
      public :: fixed_answer
      contains
      integer*4 function fixed_answer()
      i = 2
      fixed_answer = i
      end function fixed_answer
      end module fixed
