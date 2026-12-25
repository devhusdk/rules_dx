W=$1; mkdir -p "$W/root"; J=$W/julia-1.13.5
one() { (ulimit -S -s "$1"; shift; env -i PATH="$PATH" HOME=/nonexistent RULES_JULIA_ENV= "$@" "$J/bin/julia" --startup-file=no "--sysimage=$J/lib/julia/sys.so" "$PWD/probe.jl" "$PWD/common.jl"); }
for i in 0 1 2 3 4 5 6 7; do one 8192 > "$W/same$i"; done
one 65536 TMPDIR="$W/root" DX_A=1 DX_B=1 > "$W/host"
grep -h -E '^(ADDR|GC)' "$W"/same? "$W/host"
cat "$W/same0"
for f in "$W"/same[1-7] "$W/host"; do echo "== diff same0 $(basename "$f")"; diff "$W/same0" "$f" | head -40; done
uname -a; ldd --version | head -1; nproc; getconf PAGESIZE
