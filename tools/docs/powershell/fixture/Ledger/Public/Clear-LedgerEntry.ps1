function Clear-LedgerEntry {
    param($Ledger, $Index)
    $Ledger.Entries[$Index] = $null
}
