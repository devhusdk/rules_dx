Get-Volume | Format-Table DriveLetter, FileSystem, Size, SizeRemaining
$buffer = [byte[]]::new(64MB)
[Random]::new(1).NextBytes($buffer)
foreach ($maximum in 1048576, 51300) {
    $file = "D:\probe-$maximum.vhdx"
    @(
        "create vdisk file=$file maximum=$maximum type=expandable"
        'attach vdisk'
        'convert gpt'
        'create partition primary'
        'assign letter=V'
    ) | diskpart | Out-Null
    Format-Volume -DriveLetter V -DevDrive -Force | Format-Table FileSystem, Size, SizeRemaining
    foreach ($round in 1..8) {
        foreach ($n in 1..40) {
            $s = [IO.File]::Create("V:\f$n")
            foreach ($i in 1..4) { $s.Write($buffer, 0, $buffer.Length) }
            $s.Dispose()
        }
        Remove-Item V:\f*
        $vhd = (Get-Item $file).Length / 1GB
        $left = (Get-Volume V).SizeRemaining / 1GB
        $host_left = (Get-Volume D).SizeRemaining / 1GB
        "max=$maximum round=$round vhdx=$vhd V_free=$left D_free=$host_left"
    }
    1..3 | ForEach-Object { Copy-Item (Get-Process -Id $PID).Path "V:\c$_" }
    @("select vdisk file=$file", 'detach vdisk') | diskpart | Out-Null
    Remove-Item $file
}
