# The free suite on Windows, in native PowerShell: the same tests, data and JSON as suite.py has for macOS and Linux.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File wow.ps1                      by hand: shows each test, leaves wow-windows.json here
#   ... -File wow.ps1 -Hosted                                                        for host.py, over SSH: one JSON object per line
#
# Options: -Quick (2 runs per test), -Only "copy,find", -Repeats 2 (rounds, by hand). tests.json has to lie beside it.
#
# It changes nothing: no installs, no settings, no admin rights. What it needs (PowerShell 7, Node, ripgrep, uv, and Git where there's no
# native one) are the makers' official zip files, checked against the sums in tests.json and unpacked into a folder of its own in the
# temp folder. PATH changes for this process only. The folder is removed at the end. Microsoft Defender stays as it is.
# Times are taken inside Windows, in a fresh PowerShell without a profile for each command, as an agent has it. Starting that shell isn't
# in them; it's a line of its own. Runs in Windows PowerShell 5.1.
param([switch]$Hosted, [switch]$Quick, [string]$Only = '', [string]$Skip = '', [int]$Repeats = 1)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Set-StrictMode -Version 2
try { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false } catch { Write-Verbose 'no console' }
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$Here = Split-Path -Parent $MyInvocation.MyCommand.Path
$Conf = [IO.File]::ReadAllText((Join-Path $Here 'tests.json')) | ConvertFrom-Json
$Pins = $Conf.pins
$Sep = [IO.Path]::DirectorySeparatorChar
$W = Join-Path ([IO.Path]::GetTempPath().TrimEnd($Sep)) 'wow-bench'
$Inv = [Globalization.CultureInfo]::InvariantCulture

function Now { [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ", $Inv) }
function P { $r = $W; foreach ($a in $args) { $r = Join-Path $r $a }; $r }
# Without this computer's or anybody's name.
function Clean([string]$text) {
  foreach ($x in @($W, $env:USERPROFILE, $env:COMPUTERNAME, $env:USERNAME, $env:USERDOMAIN)) { if ($x -and $x.Length -gt 2) { $text = $text.Replace($x, '<private>') } }
  $text
}

# --- What it says ---

$Round = $null
function Say([hashtable]$e) {
  if ($Hosted) { [Console]::Out.WriteLine((ConvertTo-Json $e -Compress -Depth 8)); [Console]::Out.Flush(); return }
  switch ($e.event) {
    'step' { Write-Host "  ... $($e.text)" -ForegroundColor DarkGray }
    'facts' { $script:Round.facts = $e.facts }
    'ready' { $script:Round.tests[$e.test] = @{ at = (Now); variants = [ordered]@{} } }
    'sample' {
      $v = $script:Round.tests[$e.test].variants
      if (-not $v.Contains($e.variant)) { $v[$e.variant] = @{ command = $e.command; samples = @() } }
      $s = @{ s = $e.s; at = $e.at }; if ($e.ContainsKey('extra')) { $s.extra = $e.extra }
      $v[$e.variant].samples += $s
    }
    'skipped' { $script:Round.tests[$e.test].skipped = $e.why; Write-Host "  - $($e.test): skipped. $($e.why)" -ForegroundColor Yellow }
    'done' {
      if ($e.ContainsKey('test_ran')) { $script:Round.tests[$e.test].test_ran = $e.test_ran }
      Write-Host "  $(($Conf.tests | Where-Object { $_.id -eq $e.test }).title)" -ForegroundColor White
      foreach ($k in $script:Round.tests[$e.test].variants.Keys) {
        $a = @($script:Round.tests[$e.test].variants[$k].samples | ForEach-Object { $_.s } | Sort-Object)
        $n = $a.Count; $mid = if ($n % 2) { $a[($n - 1) / 2] } else { ($a[$n / 2 - 1] + $a[$n / 2]) / 2 }
        Write-Host ("    {0,-10} {1,9:0.000} s   " -f $k, $mid) -ForegroundColor Cyan -NoNewline; Write-Host "$n runs, $($a[0]) to $($a[-1])" -ForegroundColor DarkGray
      }
    }
  }
}
# host.py answers once the computer is quiet, and says after each test whether it has to be taken again. It does that with files beside this
# script, signal-1, signal-2 and so on, as nothing that's sent through ssh's stdin arrives in a script here. Looked for only between tests.
$script:Signals = 0
function Ask {
  if (-not $Hosted) { return 'go' }
  $script:Signals++
  $file = Join-Path $Here "signal-$($script:Signals)"; $clock = [Diagnostics.Stopwatch]::StartNew()
  while (-not [IO.File]::Exists($file)) {
    # Longer than host.py ever waits for a quiet computer. Then it's gone, and this cleans up and ends.
    if ($clock.Elapsed.TotalMinutes -gt 45) { throw 'no signal from the Mac for 45 minutes' }
    Start-Sleep -Milliseconds 100
  }
  $word, $from = [IO.File]::ReadAllText($file).Trim() -split ' '
  # The process that wrote it has to be gone before anything is measured.
  $clock = [Diagnostics.Stopwatch]::StartNew()
  while ($clock.Elapsed.TotalSeconds -lt 30 -and (Get-Process -Id ([int]$from) -ErrorAction SilentlyContinue)) { Start-Sleep -Milliseconds 100 }
  Start-Sleep 1
  Say @{ event = 'heard'; signal = $script:Signals }
  $word
}

# --- Tools ---

function Get-Zip([string]$url, [string]$sha, [string]$to) {
  Say @{ event = 'step'; text = "$(($url -split '/')[-1]) (official zip file, in a folder of its own)" }
  $zip = P 'dl.zip'
  (New-Object Net.WebClient).DownloadFile($url, $zip)
  if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sha) { throw "the checksum of $url is wrong" }
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  [IO.Compression.ZipFile]::ExtractToDirectory($zip, $to)
  Remove-Item $zip
}
# What a program is made for, from its header: ARM64, x64, x86.
function Get-Machine([string]$exe) {
  try {
    $f = [IO.File]::Open($exe, 'Open', 'Read', 'ReadWrite'); $b = New-Object byte[] 4096; [void]$f.Read($b, 0, 4096); $f.Close()
    switch ([BitConverter]::ToUInt16($b, [BitConverter]::ToInt32($b, 60) + 4)) { 0xAA64 { 'ARM64' } 0x8664 { 'x64' } 0x14c { 'x86' } default { 'unknown' } }
  } catch { 'unknown' }
}
function Get-Exe([string]$name) { $c = @(Get-Command $name -CommandType Application -ErrorAction SilentlyContinue)[0]; if ($c) { $c.Path } }
$Arm = $env:PROCESSOR_ARCHITECTURE -eq 'ARM64' -or $env:PROCESSOR_ARCHITEW6432 -eq 'ARM64'
function Get-Tool([string]$exe, [string]$version) {
  $m = Get-Machine $exe
  @{ version = (Clean $version); runs = $(if ($m -eq 'unknown') { 'unknown' } elseif (($m -eq 'ARM64') -eq $Arm) { 'native' } else { "emulated ($m)" }) }
}
$Ps51 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$Ps7 = P 'tools' 'pwsh' 'pwsh.exe'

# Runs a program without showing anything, and with a time limit. Not with PowerShell's 2>$null: in 5.1 that turns a mere warning into an error.
function Invoke-Quiet([string]$exe, [string]$arguments, [int]$seconds = 300) {
  $info = New-Object Diagnostics.ProcessStartInfo $exe, $arguments
  $info.UseShellExecute = $false; $info.CreateNoWindow = $true; $info.RedirectStandardInput = $true; $info.RedirectStandardOutput = $true; $info.RedirectStandardError = $true
  $p = [Diagnostics.Process]::Start($info); $p.StandardInput.Close()
  [void]$p.StandardOutput.ReadToEndAsync(); [void]$p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit($seconds * 1000)) { try { $p.Kill() } catch { Write-Verbose 'it has just ended' } }
}
# Runs a script in a fresh PowerShell without a profile. Returns what it printed, and the seconds between its two clock marks.
function Invoke-Fresh([string]$shell, [string]$code, [string]$cwd, [switch]$Loose) {
  $file = P 'tmp' 'run.ps1'; $mark = P 'tmp' 'seconds'
  if (Test-Path -LiteralPath $mark) { Remove-Item -LiteralPath $mark }
  # Stop, or a command that isn't there would count as a very fast success.
  $body = "`$ErrorActionPreference = 'Stop'; `$ProgressPreference = 'SilentlyContinue'`r`nSet-Location -LiteralPath '$cwd'`r`n`$LASTEXITCODE = 0`r`n`$wow_clock = [Diagnostics.Stopwatch]::StartNew()`r`n$code`r`n" +
    "`$wow_code = `$LASTEXITCODE`r`n[IO.File]::WriteAllText('$mark', `$wow_clock.Elapsed.TotalSeconds.ToString([Globalization.CultureInfo]::InvariantCulture))`r`nexit `$wow_code"
  # With a BOM: 5.1 takes a script without one for the old code page, which breaks a path with an umlaut in it.
  [IO.File]::WriteAllText($file, $body, (New-Object Text.UTF8Encoding $true))
  # With an empty stdin and a time limit.
  $info = New-Object Diagnostics.ProcessStartInfo $shell, "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$file`""
  $info.UseShellExecute = $false; $info.CreateNoWindow = $true; $info.RedirectStandardInput = $true; $info.RedirectStandardOutput = $true; $info.RedirectStandardError = $true
  $p = [Diagnostics.Process]::Start($info); $p.StandardInput.Close()
  $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
  if (-not $p.WaitForExit(600000)) {
    Invoke-Quiet 'taskkill.exe' "/T /F /PID $($p.Id)" 30   # that one process and what it started
    throw "stopped after 600 s: $code"
  }
  # Something it left in the background may hold its output open.
  if (-not [Threading.Tasks.Task]::WaitAll([Threading.Tasks.Task[]]@($o, $e), 60000)) { throw "something it started is still running: $code" }
  $out = ($o.Result + $e.Result).TrimEnd() -replace "`r`n", "`n"; $code_ = $p.ExitCode
  if (-not (Test-Path -LiteralPath $mark) -or ($code_ -ne 0 -and -not $Loose)) { throw "exit ${code_}: $($out.Substring([Math]::Max(0, $out.Length - 600)))" }
  @{ s = [double]::Parse([IO.File]::ReadAllText($mark), $Inv); out = $out; code = $code_ }
}
function Remove-Tree([string]$path) {
  # rd takes paths longer than 260 characters this way, and read-only files.
  for ($i = 0; $i -lt 5 -and (Test-Folder $path); $i++) {
    if ($i) { Start-Sleep 2 }   # Defender may still have a file open
    Invoke-Quiet 'cmd.exe' "/c rd /s /q `"\\?\$path`""
  }
}
function Test-Folder([string]$path) { [IO.Directory]::Exists($path) }

function Initialize-Suite {
  Remove-Tree $W
  if (Test-Folder $W) { throw 'the folder of an earlier run is still in use' }
  $free = (New-Object IO.DriveInfo $W.Substring(0, 1)).AvailableFreeSpace / 1e9
  if ($free -lt 6) { throw ('only {0:0.0} GB are free here; this needs up to 6 GB for a while' -f $free) }
  foreach ($d in 'tmp', 'tools', 'cache', 'wt') { [void][IO.Directory]::CreateDirectory((P $d)) }
  if (-not $Arm) { throw 'tests.json has the checksums of the ARM64 tools only, so far' }
  $s = $Pins.sha256
  Get-Zip "https://github.com/PowerShell/PowerShell/releases/download/v$($Pins.powershell)/PowerShell-$($Pins.powershell)-win-arm64.zip" $s.'powershell-windows' (P 'tools' 'pwsh')
  Get-Zip "https://nodejs.org/dist/v$($Pins.node)/node-v$($Pins.node)-win-arm64.zip" $s.'node-windows' (P 'tools' 'nodezip')
  Move-Item (P 'tools' 'nodezip' "node-v$($Pins.node)-win-arm64") (P 'tools' 'node')
  Get-Zip "https://github.com/BurntSushi/ripgrep/releases/download/$($Pins.ripgrep)/ripgrep-$($Pins.ripgrep)-aarch64-pc-windows-msvc.zip" $s.'ripgrep-windows' (P 'tools' 'rgzip')
  Move-Item (P 'tools' 'rgzip' "ripgrep-$($Pins.ripgrep)-aarch64-pc-windows-msvc") (P 'tools' 'rg')
  Get-Zip "https://github.com/astral-sh/uv/releases/download/$($Pins.uv)/uv-aarch64-pc-windows-msvc.zip" $s.'uv-windows' (P 'tools' 'uv')
  $path = @((P 'tools' 'node'), (P 'tools' 'pnpm' 'node_modules' '.bin'), (P 'tools' 'rg'), (P 'tools' 'uv'), $env:Path)
  # An emulated Git would be slower than it has to be.
  $git = Get-Exe 'git'
  if (-not $git -or (Get-Machine $git) -ne 'ARM64') {
    Say @{ event = 'step'; text = 'Git (official ARM64 zip file; the one here is missing or emulated)' }
    Get-Zip "https://github.com/git-for-windows/git/releases/download/$($Pins.mingit_tag)/MinGit-$($Pins.mingit)-arm64.zip" $s.'mingit-windows' (P 'tools' 'git')
    $path = @((P 'tools' 'git' 'cmd')) + $path
  }
  $env:Path = $path -join ';'
  $set = @{ CI = 'true'; TEMP = (P 'tmp'); TMP = (P 'tmp'); npm_config_cache = (P 'cache' 'npm'); npm_config_audit = 'false'; npm_config_fund = 'false'; npm_config_update_notifier = 'false'
    npm_config_prefer_offline = 'true'; pnpm_config_store_dir = (P 'cache' 'pnpm'); UV_CACHE_DIR = (P 'cache' 'uv'); UV_PYTHON = $Pins.python
    UV_PYTHON_INSTALL_DIR = (P 'tools' 'python'); UV_PYTHON_PREFERENCE = 'only-managed'; UV_PYTHON_INSTALL_REGISTRY = '0'; UV_PYTHON_INSTALL_BIN = '0'; UV_NO_PROGRESS = '1'
    POWERSHELL_TELEMETRY_OPTOUT = '1'; POWERSHELL_UPDATECHECK = 'Off'; GIT_TERMINAL_PROMPT = '0'
    GIT_CONFIG_COUNT = '3'; GIT_CONFIG_KEY_0 = 'advice.detachedHead'; GIT_CONFIG_VALUE_0 = 'false'; GIT_CONFIG_KEY_1 = 'core.autocrlf'; GIT_CONFIG_VALUE_1 = 'false'; GIT_CONFIG_KEY_2 = 'core.longpaths'; GIT_CONFIG_VALUE_2 = 'true' }
  foreach ($k in $set.Keys) { Set-Item "env:$k" $set[$k] }
  [void](Invoke-Fresh $Ps7 "npm install --silent --prefix '$(P 'tools' 'pnpm')' pnpm@$($Pins.pnpm)" $W)
  foreach ($r in $Pins.repos.PSObject.Properties) {
    Say @{ event = 'step'; text = "$($r.Name) $($r.Value.tag) and its packages" }
    [void](Invoke-Fresh $Ps7 "git init -q -b main $($r.Name); Set-Location $($r.Name); git fetch -q --depth 1 $($r.Value.url) tag $($r.Value.tag) && git reset -q --hard $($r.Value.tag)" $W)
  }
  [void](Invoke-Fresh $Ps7 'npm ci' (P 'axios'))
  [void](Invoke-Fresh $Ps7 'pnpm install --frozen-lockfile' (P 'jotai'))
  $r = Invoke-Fresh $Ps7 'uv sync --frozen' (P 'flask') -Loose
  $script:PythonWorks = $r.code -eq 0
  $script:PythonWhy = Clean ($r.out.Substring([Math]::Max(0, $r.out.Length - 300)))
}

function Get-Facts {
  $reg = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  $cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
  $mem = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory
  $drive = $W.Substring(0, 1)
  $fs = (New-Object IO.DriveInfo $drive).DriveFormat
  $defender = 'unknown'
  try { $defender = [bool](Get-MpComputerStatus).RealTimeProtectionEnabled } catch { Write-Verbose 'no answer from Defender' }
  $tools = [ordered]@{}
  foreach ($t in @('git', 'git --version'), @('node', 'node --version'), @('uv', 'uv --version'), @('rg', 'rg --version')) {
    $tools[$t[0]] = Get-Tool (Get-Exe $t[0]) ((Invoke-Fresh $Ps7 $t[1] $W).out -split "`n")[0]
  }
  $tools['npm'] = @{ version = (Invoke-Fresh $Ps7 'npm --version' $W).out; runs = $tools['node'].runs }
  $tools['pnpm'] = @{ version = (Invoke-Fresh $Ps7 'pnpm --version' $W).out; runs = $tools['node'].runs }
  $tools["tsc (jotai's)"] = @{ version = (Invoke-Fresh $Ps7 '.\node_modules\.bin\tsc --version' (P 'jotai')).out; runs = $tools['node'].runs }
  $tools['shell'] = Get-Tool $Ps7 "PowerShell $((Invoke-Fresh $Ps7 '"$($PSVersionTable.PSVersion)"' $W).out)"
  $tools['shell 5.1'] = Get-Tool $Ps51 "Windows PowerShell $((Invoke-Fresh $Ps51 '"$($PSVersionTable.PSVersion)"' $W).out)"
  @{ os = "Windows 11 $($reg.DisplayVersion) ($($reg.EditionID))"; kernel = "Windows NT 10.0.$($reg.CurrentBuild).$($reg.UBR)"; arch = $env:PROCESSOR_ARCHITECTURE; cpu = $cpu.Name.Trim()
    cpus = [Environment]::ProcessorCount; memory_gb = [int][Math]::Round($mem / 1GB); filesystem = $(if ($fs -eq 'ReFS') { 'ReFS (Dev Drive)' } else { $fs }); defender_real_time = $defender; tools = $tools }
}

# --- What is measured ---

$Deps = @{ axios = 'node_modules'; jotai = 'node_modules'; flask = '.venv' }
$Done = @{ axios = 'node_modules\.package-lock.json'; jotai = 'node_modules\.modules.yaml'; flask = '.venv\pyvenv.cfg' }
$Install = @{ axios = 'npm ci'; jotai = 'pnpm install --offline --frozen-lockfile'; flask = 'uv sync --offline --frozen' }
function Measure-Files([string]$p) { @([IO.Directory]::GetFiles($p, '*', 'AllDirectories')).Count }
function Remove-Worktree([string]$project, [string[]]$names) {
  foreach ($n in $names) { Remove-Tree (P 'wt' $n) }
  [void](Invoke-Fresh $Ps7 'git worktree prune' (P $project))
}
function Measure-Worktree([string]$project, [string]$how) {
  $wt = P 'wt' 'one'; $d = $Deps[$project]
  Remove-Worktree $project @('one')
  $then = if ($how -eq 'install') { $Install[$project] + ' | Out-Null' } else { "robocopy '$(P $project $d)' $d /E /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null; if (`$LASTEXITCODE -lt 8) { `$LASTEXITCODE = 0 }" }
  $r = Invoke-Fresh $Ps7 "git worktree add -q --detach '$wt'; Set-Location '$wt'; $then" (P $project)
  if (-not (Test-Path -LiteralPath (Join-Path $wt $Done[$project]))) { throw 'the worktree has no packages' }
  $x = @{}
  if ($project -eq 'axios') { $x.files = Measure-Files (Join-Path $wt $d); if ($x.files -lt 0.97 * (Measure-Files (P $project $d))) { throw "only $($x.files) files" } }
  @{ s = $r.s; extra = $x }
}
function Test-Worktree([string]$project) {
  $t = @{ axios = '.\node_modules\.bin\vitest run --project unit tests/unit/axios.test.js'; jotai = '.\node_modules\.bin\vitest run tests/vanilla/basic.test.tsx'; flask = '.\.venv\Scripts\python -m pytest -q tests/test_config.py' }
  $r = Invoke-Fresh $Ps7 $t[$project] (P 'wt' 'one') -Loose
  Remove-Worktree $project @('one')
  $e = @{ test_ran = ($r.code -eq 0) }
  if ($r.code -ne 0) { $e.test_output = Clean $r.out.Substring([Math]::Max(0, $r.out.Length - 300)) }
  $e
}
function Measure-Five([string]$how) {
  $names = 1..5 | ForEach-Object { "five$_" }
  Remove-Worktree 'axios' $names
  $drive = New-Object IO.DriveInfo $W.Substring(0, 1); $before = $drive.AvailableFreeSpace
  $src = P 'axios' 'node_modules'
  $one = if ($how -eq 'install') { 'npm ci' } else { "robocopy `"$src`" node_modules /E /MT:16 /NFL /NDL /NJH /NJS /NP" }
  # Made in a row, as Git can't make two at the same moment; filled side by side, each in a process of its own.
  $code = "foreach (`$n in '$($names -join "','")') { git worktree add -q --detach `"$(P 'wt')$Sep`$n`" }; " +
    "`$p = foreach (`$n in '$($names -join "','")') { Start-Process cmd.exe -NoNewWindow -PassThru -WorkingDirectory `"$(P 'wt')$Sep`$n`" -RedirectStandardOutput `"$(P 'tmp')$Sep`$n.log`" -ArgumentList '/c $one' }; `$p | Wait-Process; `$LASTEXITCODE = 0"
  $r = Invoke-Fresh $Ps7 $code (P 'axios')
  foreach ($n in $names) { if (-not (Test-Path -LiteralPath (Join-Path (P 'wt' $n) $Done.axios))) { throw "$n has no packages: $([IO.File]::ReadAllText((P 'tmp' "$n.log")))" } }
  $x = @{ disk_mb = [int](($before - $drive.AvailableFreeSpace) / 1e6) }
  Remove-Worktree 'axios' $names
  @{ s = $r.s; extra = $x }
}
function Measure-Copy([string]$shell, [string]$code) {
  $to = P 'wt' 'copy'; Remove-Tree $to
  $r = Invoke-Fresh $shell ($code.Replace('{from}', "'$(P 'axios' 'node_modules')'").Replace('{to}', "'$to'")) $W
  @{ s = $r.s; extra = @{ files = (Measure-Files $to) } }
}
function Measure-Delete([string]$shell, [string]$code) {
  $to = P 'wt' 'copy'
  if (-not (Test-Folder $to)) { [void](Measure-Copy $Ps7 'robocopy {from} {to} /E /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null; $LASTEXITCODE = 0') }
  $r = Invoke-Fresh $shell ($code.Replace('{to}', "'$to'").Replace('{raw}', $to)) $W
  # Windows may show a deleted folder for a moment longer.
  for ($i = 0; $i -lt 50 -and (Test-Folder $to); $i++) { Start-Sleep -Milliseconds 100 }
  if (Test-Folder $to) { throw 'it is still there' }
  @{ s = $r.s }
}
function Measure-Lines([string]$shell, [string]$code) {
  $r = Invoke-Fresh $shell $code (P 'axios')
  @{ s = $r.s; extra = @{ lines = @($r.out -split "`n" | Where-Object { $_.Trim() }).Count } }
}
$script:Edits = 0
function Measure-Check([string]$code) {
  $script:Edits++
  $f = P 'jotai' $Pins.edit
  $text = [IO.File]::ReadAllText($f)
  try {
    [IO.File]::WriteAllText($f, "// Edit $($script:Edits)`n$text")
    $r = Invoke-Fresh $Ps7 $code (P 'jotai') -Loose
  } finally { [IO.File]::WriteAllText($f, $text) }
  $out = $r.out -replace "$([char]27)\[[0-9;]*m", ''
  if ($r.code -ne 0) { throw "the check failed: $($out.Substring([Math]::Max(0, $out.Length - 500)))" }
  $x = @{ output_chars = $out.Length }
  if ($out -match 'Tests\s+(\d+) passed') { $x.tests_passed = [int]$Matches[1] }
  else { throw "no tests ran: $($out.Substring([Math]::Max(0, $out.Length - 300)))" }
  @{ s = $r.s; extra = $x }
}
function Measure-Tests {
  $r = Invoke-Fresh $Ps7 "$B\vitest run" (P 'jotai')
  if (($r.out -replace "$([char]27)\[[0-9;]*m", '') -notmatch 'Tests\s+(\d+) passed') { throw 'no tests ran' }
  @{ s = $r.s; extra = @{ tests_passed = [int]$Matches[1] } }
}
function Measure-Here([scriptblock]$go) { $c = [Diagnostics.Stopwatch]::StartNew(); & $go | Out-Null; @{ s = $c.Elapsed.TotalSeconds } }

$Word = $Pins.search_for; $Name = $Pins.find_name; $F = $Pins.edit; $B = '.\node_modules\.bin'
$Search = "Get-ChildItem node_modules -Recurse -File | Select-String -SimpleMatch -CaseSensitive '$Word' | ForEach-Object { `"`$_`" }"
$Find = "Get-ChildItem . -Recurse -File -Filter $Name | ForEach-Object FullName"
$Copy = 'Copy-Item {from} {to} -Recurse'; $Delete = 'Remove-Item -LiteralPath {to} -Recurse -Force'
function V([string]$name, [string]$command, [scriptblock]$go) { @{ name = $name; command = $command; go = $go } }
# The first variant is the usual way. Where both PowerShells are measured, what counts later is the fastest of all ways here.
$Tests = [ordered]@{
  worktree_npm = @((V 'install' 'git worktree add; npm ci' { Measure-Worktree 'axios' 'install' }), (V 'copy' 'git worktree add; robocopy /E /MT:16 from the main checkout, by hand' { Measure-Worktree 'axios' 'copy' }))
  worktree_five = @((V 'install' '5 x git worktree add && npm ci' { Measure-Five 'install' }), (V 'copy' '5 x git worktree add && robocopy, by hand' { Measure-Five 'copy' }))
  worktree_pnpm = @(, (V 'install' 'git worktree add; pnpm install --offline --frozen-lockfile' { Measure-Worktree 'jotai' 'install' }))
  worktree_python = @(, (V 'install' 'git worktree add; uv sync --offline --frozen' { if (-not $script:PythonWorks) { throw "uv can't set flask up here: $script:PythonWhy" }; Measure-Worktree 'flask' 'install' }))
  copy = @((V 'ps7' 'Copy-Item -Recurse' { Measure-Copy $Ps7 $Copy }), (V 'ps51' 'Copy-Item -Recurse' { Measure-Copy $Ps51 $Copy }), (V 'robocopy' 'robocopy /E /MT:16' { Measure-Copy $Ps7 'robocopy {from} {to} /E /MT:16 /NFL /NDL /NJH /NJS /NP | Out-Null; if ($LASTEXITCODE -lt 8) { $LASTEXITCODE = 0 }' }))
  delete = @((V 'ps7' 'Remove-Item -Recurse -Force' { Measure-Delete $Ps7 $Delete }), (V 'ps51' 'Remove-Item -Recurse -Force' { Measure-Delete $Ps51 $Delete }), (V 'rd' 'cmd /c rd /s /q' { Measure-Delete $Ps7 'cmd /c rd /s /q "{raw}"' }))
  search = @((V 'ps7' "Get-ChildItem -Recurse -File | Select-String $Word" { Measure-Lines $Ps7 $Search }), (V 'ps51' "Get-ChildItem -Recurse -File | Select-String $Word" { Measure-Lines $Ps51 $Search }), (V 'findstr' "findstr /s /n /l $Word node_modules\*" { Measure-Lines $Ps7 "findstr /s /n /l $Word node_modules\* 2>`$null" }))
  search_rg = @(, (V 'rg' "rg -uu -n $Word node_modules" { Measure-Lines $Ps7 "rg -uu -n $Word node_modules" }))
  find = @((V 'ps7' "Get-ChildItem -Recurse -Filter $Name" { Measure-Lines $Ps7 $Find }), (V 'ps51' "Get-ChildItem -Recurse -Filter $Name" { Measure-Lines $Ps51 $Find }), (V 'dir' "cmd /c dir /s /b $Name" { Measure-Lines $Ps7 "cmd /c dir /s /b $Name" }))
  check = @((V 'all' 'pnpm test' { Measure-Check 'pnpm test' }), (V 'scoped' 'prettier, eslint, tsc and the related tests, by hand' { Measure-Check "$B\prettier --check $F && $B\eslint $F && $B\tsc --noEmit && $B\vitest related --run $F" }))
  types = @(, (V 'tsc' 'tsc --noEmit' { @{ s = (Invoke-Fresh $Ps7 "$B\tsc --noEmit" (P 'jotai')).s } }))
  unit = @(, (V 'vitest' 'vitest run' { Measure-Tests }))
  git_status = @(, (V 'git' 'git status --short' { Push-Location (P 'axios'); try { Measure-Here { $null | git status --short } } finally { Pop-Location } }))
  node_start = @(, (V 'node' 'node -e 0' { Measure-Here { $null | node -e 0 } }))
  shell_start = @((V 'ps7' 'pwsh -NoProfile -Command exit' { Measure-Here { $null | & $Ps7 -NoProfile -NonInteractive -Command exit } }), (V 'ps51' 'powershell -NoProfile -Command exit' { Measure-Here { $null | & $Ps51 -NoProfile -NonInteractive -Command exit } }))
}

function Invoke-Test($t) {
  $variants = $Tests[$t.id]; $n = if ($Quick) { 2 } else { $t.n }
  do {
    Say @{ event = 'ready'; test = $t.id }
    [void](Ask)
    try {
      # One unmeasured run each, so that all systems have the files in memory. Then the variants take turns.
      # One that fails here is left out, and named; the others are measured.
      $fit = @(); $failed = [ordered]@{}
      foreach ($v in $variants) {
        try { [void](& $v.go); $fit += $v } catch { $failed[$v.name] = Clean "$_" }
        Say @{ event = 'alive' }
      }
      if (-not $fit.Count) { throw (@($failed.Values) -join ' | ') }
      for ($i = 0; $i -lt $n; $i++) {
        foreach ($v in $fit) {
          $at = Now; $r = & $v.go
          $e = @{ event = 'sample'; test = $t.id; variant = $v.name; command = $v.command; s = [Math]::Round($r.s, 5); at = $at }
          if ($r.ContainsKey('extra')) { $e.extra = $r.extra }
          Say $e
        }
      }
      $d = @{ event = 'done'; test = $t.id }
      if ($failed.Count) { $d.left_out = $failed }
      $project = @{ worktree_npm = 'axios'; worktree_pnpm = 'jotai'; worktree_python = 'flask' }[$t.id]
      if ($project) { $x = Test-Worktree $project; foreach ($k in $x.Keys) { $d[$k] = $x[$k] } }
      Say $d
    } catch { Say @{ event = 'skipped'; test = $t.id; why = (Clean "$_") } }
  } while ((Ask) -eq 'again')
}

$rounds = @(); $oldPath = $env:Path; $oldTemp = $env:TEMP; $ok = $false
try {
  for ($k = 0; $k -lt $Repeats; $k++) {
    if ($k -gt 0) { Start-Sleep 60 }
    $script:Round = @{ started = (Now); where = 'unknown'; tests = [ordered]@{}; facts = $null }
    $env:Path = $oldPath
    Initialize-Suite
    Say @{ event = 'facts'; facts = (Get-Facts) }
    $wanted = @($Only -split ',' | Where-Object { $_ })
    foreach ($t in $Conf.tests) {
      if (-not $Tests.Contains($t.id) -or ($wanted.Count -and $wanted -notcontains $t.id) -or ($Skip -split ',') -contains $t.id) { continue }
      Invoke-Test $t
    }
    $script:Round.ended = Now; $script:Round.round = $k + 1
    $rounds += $script:Round
  }
  $ok = $true
} finally {
  Say @{ event = 'step'; text = 'cleaning up' }
  Set-Location $Here
  $env:TEMP = $oldTemp; $env:TMP = $oldTemp
  Remove-Tree $W
}
if ($ok) { Say @{ event = 'end'; cleaned = (-not (Test-Folder $W)) } }
if ($ok -and -not $Hosted) {
  $file = Join-Path $Here 'wow-windows.json'
  [IO.File]::WriteAllText($file, (ConvertTo-Json @{ schema = 1; system = 'windows'; trial = [bool]$Quick; rounds = $rounds } -Depth 12))
  Write-Host "`n  Saved in $file" -ForegroundColor Green
}
