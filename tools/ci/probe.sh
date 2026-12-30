set -x
curl -fsSLo j.zip https://julialang-s3.julialang.org/bin/winnt/x64/1.13/julia-1.13.5-win64.zip
mkdir stock ours
/c/Windows/System32/tar.exe -xf j.zip -C stock
cp -r stock/julia-1.13.5 ours/
ls -l dlls
trial() {
  local julia=$1/julia-1.13.5/bin/julia.exe
  for case in "Churn 4M 0" "Churn 1M 0" "Leftover 4M 0200" "Leftover 4M 4095" "Placed 4M 1" "Placed 4M -64" "Listed 4M 1" "Listed 4M 2" "Cloned 4M -90000" "Cloned 4M 1" "Ended 4M -90000" "Ended 4M 1"; do
    read -r pkg inc ticks <<<"$case"
    mkdir -p "root"
    DX_TICKS=$ticks JULIA_CPU_TARGET=generic timeout 300 "$julia" --startup-file=no julia/tests/package_image.jl "$(cygpath -m "$PWD/root")" "$pkg" "$inc" >out.txt 2>err.txt
    echo "RESULT $1 $case rc=$?"
    tail -5 err.txt
    head -1 out.txt
    sed 1d out.txt | tr -d '\r' | while read -r f; do echo "HASH $1 $pkg $(sha256sum "$(cygpath -u "$f")" | cut -c1-16) ${f##*.}"; done
  done
}
trial stock
cp dlls/*.dll ours/julia-1.13.5/bin/
timeout 300 ours/julia-1.13.5/bin/julia.exe --startup-file=no -e 'using InteractiveUtils, Libdl, Sockets; versioninfo(); println(filter(p -> occursin("libjulia", p), Libdl.dllist())); f(x)=try; error(x); catch e; string(e); end; println(f("a")); println(sum(Threads.@spawn(1+1) |> fetch for _ in 1:10)); println(getaddrinfo("localhost")); println(read(`cmd /c echo hi`, String)); println(stacktrace())'
echo "RESULT start rc=$?"
trial ours
exit 0
