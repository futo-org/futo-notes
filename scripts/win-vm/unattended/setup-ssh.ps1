# First-logon step (autounattend.xml): an OpenSSH server, so the host drives this VM
# with `ssh -p 2222 Quickemu@localhost` instead of typing into it over QMP.
# Keys come from authorized_keys on this ISO (F:), which you add before building it.
$ErrorActionPreference = 'Stop'
Start-Transcript -Path C:\setup-ssh.log

Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0
Set-Service sshd -StartupType Automatic
Start-Service sshd   # first start creates C:\ProgramData\ssh

# Quickemu is an administrator, so sshd reads administrators_authorized_keys, not ~\.ssh.
$keys = 'C:\ProgramData\ssh\administrators_authorized_keys'
Copy-Item F:\authorized_keys $keys
icacls $keys /inheritance:r /grant 'Administrators:F' /grant 'SYSTEM:F'
New-ItemProperty -Path HKLM:\SOFTWARE\OpenSSH -Name DefaultShell -PropertyType String -Force `
  -Value "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
Restart-Service sshd

# qemu's user-mode NAT shows up as an unidentified (Public) network.
Get-NetConnectionProfile | Set-NetConnectionProfile -NetworkCategory Private
Set-NetFirewallRule -Name OpenSSH-Server-In-TCP -Profile Any -Enabled True

# A test VM never sleeps, blanks or hibernates.
powercfg /change standby-timeout-ac 0
powercfg /change monitor-timeout-ac 0
powercfg /hibernate off
