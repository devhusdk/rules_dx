"""How the emulator of the pinned OTP tree finds its native closure."""

visibility(["//erlang/..."])

CLOSURE_DIR = "dx_closure"

RESTORE_VARIABLE = "DX_ERL_LOADER_RESTORE"

RESTORE_EVAL = 'case os:getenv("' + RESTORE_VARIABLE + '") of false -> ok; "" -> os:unsetenv("LD_LIBRARY_PATH"); Saved -> os:putenv("LD_LIBRARY_PATH", Saved) end.'
