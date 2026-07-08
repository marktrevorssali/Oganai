<#
Register oganai-daemon at user logon using Task Scheduler (Windows PowerShell)
Run as the user who wants the startup task.
#>
$Action = New-ScheduledTaskAction -Execute "powershell.exe" -Argument '-NoProfile -WindowStyle Hidden -Command "& { Start-Process -FilePath \"$env:USERPROFILE\.cargo\bin\oganai-daemon.exe\" -NoNewWindow }"'
$Trigger = New-ScheduledTaskTrigger -AtLogOn
$Principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive
Register-ScheduledTask -TaskName "OganaiDaemon" -Action $Action -Trigger $Trigger -Principal $Principal -Description "Oganai background daemon"
Write-Output "Registered Oganai scheduled task."
