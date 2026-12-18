param([Parameter(Mandatory=$true)][int]$RegisterId)
$ErrorActionPreference='Stop'
$processes = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
$ids = @($RegisterId)
do {
    $new = @($processes | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids })
    $ids += @($new | ForEach-Object { $_.ProcessId })
} while ($new.Count)
$live = @(Get-Process -Id $ids -ErrorAction SilentlyContinue)
$register = Get-Process -Id $RegisterId
[pscustomobject]@{
    hostWorkingMiB = [math]::Round($register.WorkingSet64 / 1MB, 1)
    hostPrivateMiB = [math]::Round($register.PrivateMemorySize64 / 1MB, 1)
    treeWorkingMiB = [math]::Round(($live | Measure-Object -Property WorkingSet64 -Sum).Sum / 1MB, 1)
    treePrivateMiB = [math]::Round(($live | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB, 1)
    processes = $live.Count
    cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name.Trim()
    ramGiB = [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB)
    windows = (Get-CimInstance Win32_OperatingSystem).Caption
} | ConvertTo-Json -Compress
