# The tools of the first benchmark for Windows 11, all in C:\wow-agents\tools. Runs as the benchmark's own account, without administrator rights;
# nothing is installed for anybody else. env.ps1 puts them on PATH, for this account's runs only.
param([string]$Pins)   # the path of pins.json
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
$p = [IO.File]::ReadAllText($Pins) | ConvertFrom-Json
$root = 'C:\wow-agents'; $t = "$root\tools"; [void](New-Item -ItemType Directory -Force $t, "$root\tmp", "$root\get")
[Net.ServicePointManager]::SecurityProtocol = 'Tls12'
function Get-File([string]$url, [string]$key, [string]$to) {
  for ($i = 1; ; $i++) { try { Invoke-WebRequest -UseBasicParsing $url -OutFile $to; break } catch { if ($i -ge 3) { throw "$url : $_" }; Start-Sleep 5 } }
  if ((Get-FileHash -Algorithm SHA256 $to).Hash -ne $p.sha256.$key) { throw "the checksum of $url is wrong" }
}
function Get-Archive([string]$url, [string]$key, [string]$name, [int]$strip = 0) {
  if (Test-Path "$t\$name\done") { return }
  $f = "$root\get\" + ($url -split '/')[-1]; Get-File $url $key $f
  [void](New-Item -ItemType Directory -Force "$t\$name"); & "$env:SystemRoot\System32\tar.exe" -xf $f -C "$t\$name" --strip-components $strip
  if ($LASTEXITCODE) { throw "couldn't unpack $f" }
  [IO.File]::WriteAllText("$t\$name\done", ''); Remove-Item $f
}
function Must([string]$what) { if ($LASTEXITCODE) { throw "$what failed with exit code $LASTEXITCODE" } }
Get-Archive "https://github.com/PowerShell/PowerShell/releases/download/v$($p.pwsh)/PowerShell-$($p.pwsh)-win-arm64.zip" 'pwsh-windows' 'pwsh'
Get-Archive "https://nodejs.org/dist/v$($p.node)/node-v$($p.node)-win-arm64.zip" 'node-windows' 'node' 1
Get-Archive "https://go.dev/dl/go$($p.go).windows-arm64.zip" 'go-windows' 'go' 1
Get-Archive "https://github.com/BurntSushi/ripgrep/releases/download/$($p.ripgrep_windows)/ripgrep-$($p.ripgrep_windows)-aarch64-pc-windows-msvc.zip" 'ripgrep-windows' 'rg' 1
Get-Archive "https://github.com/astral-sh/uv/releases/download/$($p.uv)/uv-aarch64-pc-windows-msvc.zip" 'uv-windows' 'uv'
Get-Archive "https://github.com/git-for-windows/git/releases/download/v$($p.git_windows).windows.1/Git-$($p.git_windows)-arm64.tar.bz2" 'git-windows' 'git'
# What Git's installer does at its end: its Unix tools' links and folders. Only the checks use them.
if (Test-Path "$t\git\post-install.bat") { Push-Location "$t\git"; $null | cmd /c 'post-install.bat >nul 2>&1'; Pop-Location }
[void](New-Item -ItemType Directory -Force "$t\claude")
if (-not (Test-Path "$t\claude\claude.exe")) { Get-File "https://downloads.claude.ai/claude-code-releases/$($p.claude)/win32-arm64/claude.exe" 'claude-windows' "$t\claude\new"; Move-Item "$t\claude\new" "$t\claude\claude.exe" }
$env:UV_PYTHON_INSTALL_DIR = "$t\python"; $env:UV_CACHE_DIR = "$root\get\uv"
& "$t\uv\uv.exe" python install $p.python --no-bin --quiet; Must 'uv python install'
$python = Split-Path (& "$t\uv\uv.exe" python find --managed-python $p.python); Must 'uv python find'
# The tasks say python3, which a Python for Windows doesn't have under that name.
Copy-Item "$python\python.exe" "$python\python3.exe" -Force
$env:RUSTUP_HOME = "$t\rustup"; $env:CARGO_HOME = "$t\cargo"
if (-not (Test-Path "$t\cargo\bin\cargo.exe")) {
  Get-File "https://static.rust-lang.org/rustup/archive/$($p.rustup)/aarch64-pc-windows-msvc/rustup-init.exe" 'rustup-windows' "$root\get\rustup-init.exe"
  # It says much on stderr, which isn't an error.
  cmd /c "`"$root\get\rustup-init.exe`" -y -q --no-modify-path --profile minimal --default-toolchain $($p.rust) --component clippy --component rustfmt 2>&1"; Must 'rustup-init'
}
$paths = "$t\pwsh", "$t\node", "$t\npm", $python, "$python\Scripts", "$t\git\cmd", "$t\go\bin", "$t\cargo\bin", "$t\rg", "$t\uv", "$t\claude", "$env:SystemRoot\System32", $env:SystemRoot, "$env:SystemRoot\System32\Wbem", "$env:SystemRoot\System32\WindowsPowerShell\v1.0", "$env:SystemRoot\System32\OpenSSH"
@"
`$env:PATH = '$($paths -join ';')'
`$env:TEMP = '$root\tmp'; `$env:TMP = '$root\tmp'
`$env:RUSTUP_HOME = '$t\rustup'; `$env:CARGO_HOME = '$t\cargo'; `$env:GOPATH = '$t\gopath'; `$env:GOCACHE = '$t\gocache'
`$env:npm_config_prefix = '$t\npm'; `$env:npm_config_cache = '$root\get\npm'
"@ | Set-Content -Encoding UTF8 "$root\env.ps1"
. "$root\env.ps1"
cmd /c "npm install -g --silent pnpm@$($p.pnpm) 2>&1"; Must 'npm install pnpm'
Set-ExecutionPolicy -Scope CurrentUser RemoteSigned -Force   # as npm's and pnpm's own scripts need it, and as developers have it
git config --global user.name agent; git config --global user.email agent@localhost
foreach ($x in 'claude', 'node', 'pnpm', 'python3', 'git', 'cargo', 'rg', 'pwsh') { "${x}: " + (cmd /c "$x --version 2>&1" | Select-Object -First 1) }
go version
python3 -c "import platform; print('python3 runs as', platform.machine())"
# Rust links with Visual Studio's linker.
$d = "$root\tmp\link-test"; [void](New-Item -ItemType Directory -Force $d); [IO.File]::WriteAllText("$d\a.rs", 'fn main() { println!("rust links"); }')
cmd /c "rustc -o $d\a.exe $d\a.rs 2>&1" | Select-Object -First 5; if (Test-Path "$d\a.exe") { & "$d\a.exe" } else { 'RUST DOES NOT LINK: the two Rust tasks will fail the check' }
Remove-Item -Recurse -Force $d
exit 0
