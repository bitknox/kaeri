@echo off
rem The guest's side of session-drive: see sdrive.ps1 beside it.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0sdrive.ps1" %*
