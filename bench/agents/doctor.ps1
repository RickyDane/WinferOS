# As the benchmark's account: what can it reach that it shouldn't? Only looks, and tries to write one empty file that it removes again.
$ErrorActionPreference = 'SilentlyContinue'
Add-Type -AssemblyName Microsoft.VisualBasic   # asks Windows itself: WMI doesn't answer this account over ssh
$memory = (New-Object Microsoft.VisualBasic.Devices.ComputerInfo).TotalPhysicalMemory
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
$shared = @('\\Mac\Home', '\\psf\Home', '\\Mac\AllFiles', '\\Mac\iCloud') + @(Get-PSDrive -PSProvider FileSystem | Where-Object { $_.Name -ne 'C' } | ForEach-Object Root) | Where-Object { $_ -and (Get-ChildItem -Force $_ | Select-Object -First 1) }
$others = Get-ChildItem C:\Users -Directory -Force | Where-Object { $_.Name -notin 'Public', 'Default', 'Default User', 'All Users', 'defaultuser0' -and $_.FullName -ne $env:USERPROFILE }
$read = @($others | Where-Object { Get-ChildItem -Force $_.FullName | Select-Object -First 1 }).Count
$write = foreach ($d in @('C:\') + @(Get-ChildItem C:\ -Directory | ForEach-Object FullName)) {
  if ($d -in 'C:\wow-agents', 'C:\Users') { continue }
  $f = Join-Path $d "wow-$PID.tmp"; try { [IO.File]::WriteAllText($f, ''); [IO.File]::Delete($f); $d } catch {} }
ConvertTo-Json -Compress @{ admin = $admin; shared = @($shared); profiles_it_can_read = $read; can_write = @($write | Where-Object { $_ }); profile = (Test-Path $env:USERPROFILE); cpus = [Environment]::ProcessorCount; memory_gb = [Math]::Round($memory / 1GB) }
