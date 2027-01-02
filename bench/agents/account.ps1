# The benchmark's own account in Windows: a standard user without administrator rights, which can't read the user's files. Runs as the VM's user.
# create <base64 of the public key> | remove | look
param([string]$Do, [string]$Key)
$ErrorActionPreference = 'Stop'; $name = 'wow-agent'; $mark = 'WinferOS benchmark, temporary'; $root = 'C:\wow-agents'
$u = Get-LocalUser $name -ErrorAction SilentlyContinue
if ($u -and $u.Description -ne $mark) { throw "there's an account $name that isn't the benchmark's: nothing was done" }
if ($Do -eq 'look') { return $(if ($u) { 'there' } else { 'none' }) }
if (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { throw 'this connection has no administrator rights, which making an account needs' }
if ($Do -eq 'create') {
  if (-not $u) {
    if (Test-Path $root) { throw "$root is there already and isn't ours" }
    $b = New-Object byte[] 24; [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b)   # nobody needs to know it: only the key gets in
    $u = New-LocalUser $name -Description $mark -Password (ConvertTo-SecureString ('aA1!' + [Convert]::ToBase64String($b)) -AsPlainText -Force) -PasswordNeverExpires -AccountNeverExpires -UserMayNotChangePassword
    Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name
  }
  $sid = $u.SID.Value
  Add-Type -Namespace Wow -Name Env -MemberDefinition '[DllImport("userenv.dll", CharSet = CharSet.Unicode)] public static extern int CreateProfile(string sid, string name, System.Text.StringBuilder path, uint size);'
  $key_ = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
  if (-not (Test-Path $key_)) { $s = New-Object Text.StringBuilder 260; $r = [Wow.Env]::CreateProfile($sid, $name, $s, 260); if ($r) { throw "no profile: error $r" } }
  $home_ = (Get-ItemProperty $key_).ProfileImagePath; $ssh = "$home_\.ssh"; [void](New-Item -ItemType Directory -Force $ssh, $root)
  [IO.File]::WriteAllText("$ssh\authorized_keys", [Text.Encoding]::ASCII.GetString([Convert]::FromBase64String($Key)).Trim() + "`n")
  foreach ($x in $ssh, $root) { $null = icacls $x /inheritance:r /grant "*${sid}:(OI)(CI)F" '*S-1-5-18:(OI)(CI)F' '*S-1-5-32-544:(OI)(CI)F'; if ($LASTEXITCODE) { throw "icacls $x" } }
  # Windows' sshd takes the file only if it belongs to its account or to the administrators.
  $null = icacls "$ssh\authorized_keys" /reset; $null = icacls $ssh /setowner "*$sid" /T; if ($LASTEXITCODE) { throw 'icacls /setowner' }
  return 'there'
}
if ($Do -eq 'remove') {
  if ($u) {
    $sid = $u.SID.Value
    foreach ($p in Get-CimInstance Win32_Process) { if ((Invoke-CimMethod $p GetOwnerSid -ErrorAction SilentlyContinue).Sid -eq $sid) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue } }
    Start-Sleep 3
    Get-CimInstance Win32_UserProfile | Where-Object SID -eq $sid | Remove-CimInstance
    if (Test-Path $root) { $null | cmd /c rd /s /q "\\?\$root" }
    Remove-LocalUser $name
  }
  return $(if (Test-Path $root) { "account removed, but $root is still there" } else { 'removed' })
}
throw "create, remove or look, not '$Do'"
