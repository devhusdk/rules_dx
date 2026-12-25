"""fetch.py OS WORK: downloads every archive by version, checks its sha256, unpacks the official Julia trees."""
import hashlib, pathlib, sys, tarfile, time, urllib.request
OS, WORK = sys.argv[1], pathlib.Path(sys.argv[2]).resolve()
B = "https://github.com/JuliaBinaryWrappers/{0}_jll.jl/releases/download/{0}-v{1}/{0}.v{2}.{3}.tar.gz"
def jll(n, tag, v, t): return B.format(n, tag, v, t)
S3 = "https://julialang-s3.julialang.org/bin/"
common = {
 "julia-src.tar.gz": ("https://github.com/JuliaLang/julia/releases/download/v1.13.5/julia-1.13.5.tar.gz", "51581d406aa4fa05f65f2abc81dcc474fb11af4833c09ed6a9f1a2cfa8b06916"),
 "utf8proc.tar.gz": ("https://github.com/JuliaStrings/utf8proc/archive/e5e799221b45bbb90f5fdc5c69b6b8dfbf017e78.tar.gz", "8b9d92ebfc6ff54cf34b0f1d5879e284aebd67f0b44999497a9c7a918061f49b")}
M, W, L = "aarch64-apple-darwin", "x86_64-w64-mingw32", "x86_64-linux-gnu"
per = {
 "macos": {
  "llvm.tar.gz": (jll("libLLVM", "20.1.8%2B2", "20.1.8", M + "-llvm_version%2B20"), "9f32ba9cb3490d4f61c3c40d1d3cb05bbf813d1214ee179095bfab3c2254e4b3"),
  "uv.tar.gz": (jll("LibUV", "2.0.1%2B22", "2.0.1", M), "12de60bf68f0df2866746b1dd19b9665992f075630a7ce6f4dbb7bc3ad44fa32"),
  "zstd.tar.gz": (jll("Zstd", "1.6.0%2B1", "1.6.0", M), "7d5cf5b4591fb9b971dc3f7811cb66013b6be2c904687c85ea07923755790a3d"),
  "unwind.tar.gz": (jll("LLVMLibUnwind", "19.1.4%2B1", "19.1.4", M), "1a1f644e08ec656f09b48d934d05efd0d82263b39dbd667d38cad942bd46756f"),
  "julia.tar.gz": (S3 + "mac/aarch64/1.13/julia-1.13.5-macaarch64.tar.gz", "4ec8cf34338493557905ac1c64b2901b7c143293fa8fb8adb9e5531cf7fcb98f"),
  "julia-1.13.4.tar.gz": (S3 + "mac/aarch64/1.13/julia-1.13.4-macaarch64.tar.gz", "8e58a1993ecbadb9a762a987eefa4e484b364a8560349609cc05e93287b9a8fe")},
 "windows": {
  "llvm.tar.gz": (jll("libLLVM", "20.1.8%2B2", "20.1.8", W + "-cxx11-llvm_version%2B20"), "815e580243ee97e5a02a5f775b3c7c64073905652566d47d10c6f7d2b9732d59"),
  "uv.tar.gz": (jll("LibUV", "2.0.1%2B22", "2.0.1", W), "5a35b6aca751c46c97e3ae75dab0db8c9684e79fe9577cf902a42d8e27bbb4bf"),
  "zstd.tar.gz": (jll("Zstd", "1.6.0%2B1", "1.6.0", W), "c8d68aa4b9e68cb908732d01c8fc5ea6f02c812f125cd9eac9a08882f6b1ba56"),
  "winlibs.zip": ("https://github.com/brechtsanders/winlibs_mingw/releases/download/15.2.0posix-14.0.0-msvcrt-r7/winlibs-x86_64-posix-seh-gcc-15.2.0-mingw-w64msvcrt-14.0.0-r7.zip", "9cd587d91ee7910dd8f9087e4bf9ac6b59a7ee594e1360601ba8a05355b9cefa"),
  "julia.tar.gz": (S3 + "winnt/x64/1.13/julia-1.13.5-win64.tar.gz", "df46d7e324f2d02d6d4eb7e6816c33100571c34a3d829c529b65ffe6933ee105"),
  "julia-1.13.4.tar.gz": (S3 + "winnt/x64/1.13/julia-1.13.4-win64.tar.gz", "0040faa2b4599745dcd129bb1b99e607082240dd1df18149eee02a74490f5188")},
 "linux": {
  "llvm.tar.gz": (jll("libLLVM", "20.1.8%2B2", "20.1.8", L + "-cxx11-llvm_version%2B20"), "7fbae13f564f99afb9f8cc9ce8f95631f2eebf5f8bc84a225d4c441d7e245131"),
  "uv.tar.gz": (jll("LibUV", "2.0.1%2B22", "2.0.1", L), "e1b328a509bedbe25f8426fee10e39e997bee10f5b141781c7a2c365e0bbb709"),
  "zstd.tar.gz": (jll("Zstd", "1.6.0%2B1", "1.6.0", L), "63ffcb400df48ca13ab85a8f85193b50bd056a3f7d8b6c6b2c9f14555ad25b6c"),
  "unwind.tar.gz": (jll("LibUnwind", "1.8.3%2B1", "1.8.3", L), "8c45bece9657cf47c90dc97d007b4d1a4e5f70df5f9e68df7ac9fb91f38b1163"),
  "julia.tar.gz": (S3 + "linux/x64/1.13/julia-1.13.5-linux-x86_64.tar.gz", "3e43b510e4174d2cf711d181eeb6980f87116224eac9d8c9a0ec21d6ec8acad1"),
  "julia-1.13.4.tar.gz": (S3 + "linux/x64/1.13/julia-1.13.4-linux-x86_64.tar.gz", "cf1658f13b91facccd57d41464d7125a0e48a1d24f49062d71532d04d4ec4130")}}[OS]
(WORK/"dl").mkdir(parents=True, exist_ok=True)
for name, (url, want) in (common | per).items():
    for attempt in range(4):
        try:
            data = urllib.request.urlopen(url, timeout=600).read(); break
        except OSError as e:
            print("retry", name, e); time.sleep(15)
    else: sys.exit("download failed " + url)
    got = hashlib.sha256(data).hexdigest()
    if got != want: sys.exit(f"{name}: sha256 {got}, wanted {want}")
    (WORK/"dl"/name).write_bytes(data); print("ok", name, len(data), flush=True)
for name, to in (("julia.tar.gz", "julia"), ("julia-1.13.4.tar.gz", "julia-1.13.4")):
    with tarfile.open(WORK/"dl"/name) as t: t.extractall(WORK/"unpack", filter="tar")
    (WORK/"unpack"/("julia-1.13.5" if to == "julia" else to)).rename(WORK/to)
if OS == "windows":
    import zipfile
    zipfile.ZipFile(WORK/"dl/winlibs.zip").extractall(WORK/"winlibs")
