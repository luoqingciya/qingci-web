@echo off
REM ============================================================
REM  qingci-web release builder -- Windows wrapper
REM
REM  release.sh is a POSIX bash script; cmd.exe cannot parse it.
REM  This wrapper locates Git Bash and delegates to it, so you can
REM  run the build from cmd / PowerShell / double-click.
REM
REM  Usage (same options as release.sh):
REM    release.cmd                  build, with checks (backend tests +
REM                                 frontend type-check & unit tests)
REM    release.cmd --skip-checks    skip the checks, just package
REM    release.cmd --no-frontend    backend only (skip frontend build)
REM    release.cmd --out D:\out     custom output directory
REM    release.cmd --help
REM
REM  Output:
REM    release\qingci-web-<version>-<timestamp>.tar.gz
REM    release\qingci-web-<version>-<timestamp>.tar.gz.sha256
REM    release\qingci-web-latest.tar.gz
REM
REM  Git Bash lookup order (first hit wins):
REM    1. QINGCI_BASH environment variable (explicit override)
REM    2. standard install roots: %ProgramFiles%\Git, %ProgramFiles(x86)%\Git,
REM       %LOCALAPPDATA%\Programs\Git
REM    3. the InstallPath registry value written by the Git for Windows
REM       installer -- this is what makes custom install roots such as
REM       D:\DevEnv\Git work without any configuration
REM    4. git.exe already on PATH -> sibling ..\bin\bash.exe
REM
REM  NOTE 1: this file is intentionally ASCII-only. cmd.exe parses batch
REM  files with the system ANSI code page (GBK on zh-CN Windows), so
REM  UTF-8 Chinese text here would be garbled.
REM
REM  NOTE 2: this file MUST use CRLF line endings. cmd.exe label lookup
REM  (call :label / goto :label) is unreliable with LF-only files.
REM  A .gitattributes entry forces eol=crlf for *.cmd -- keep it.
REM ============================================================
setlocal

REM ---- locate Git Bash -------------------------------------------------
set "BASH="
if defined QINGCI_BASH if exist "%QINGCI_BASH%" set "BASH=%QINGCI_BASH%"

if not defined BASH if exist "%ProgramFiles%\Git\bin\bash.exe" set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not defined BASH if exist "%ProgramFiles(x86)%\Git\bin\bash.exe" set "BASH=%ProgramFiles(x86)%\Git\bin\bash.exe"
if not defined BASH if exist "%LOCALAPPDATA%\Programs\Git\bin\bash.exe" set "BASH=%LOCALAPPDATA%\Programs\Git\bin\bash.exe"

if not defined BASH call :bash_from_registry "HKLM\SOFTWARE\GitForWindows"
if not defined BASH call :bash_from_registry "HKCU\SOFTWARE\GitForWindows"

if not defined BASH call :bash_from_git_on_path

if not defined BASH goto :no_bash

echo Using Git Bash: %BASH%

REM ---- delegate -------------------------------------------------------
REM Convert D:\a\b\  ->  D:/a/b/  (bash accepts drive-letter paths with
REM forward slashes; backslashes would be read as escapes).
set "HERE=%~dp0"
set "HERE=%HERE:\=/%"

REM -l (login shell) so PATH includes node / npm from the user profile.
"%BASH%" -lc "cd '%HERE%' && ./release.sh %*"
exit /b %ERRORLEVEL%

:no_bash
echo [ERROR] Git Bash not found.
echo.
echo         Looked in, in order:
echo           1. QINGCI_BASH environment variable
echo           2. standard Git install roots under Program Files / LOCALAPPDATA
echo           3. Git for Windows registry entry, i.e. custom install paths
echo           4. git.exe on PATH
echo.
echo         Fix: point the wrapper at your bash once, then rerun:
echo             setx QINGCI_BASH "D:\path\to\Git\bin\bash.exe"
echo.
echo         release.sh is a POSIX bash script and cannot run under
echo         cmd.exe directly; it needs bash to interpret it.
exit /b 1

:bash_from_registry
REM Git for Windows writes InstallPath to the registry at setup time,
REM including for custom install roots such as D:\DevEnv\Git.
for /f "tokens=2,*" %%A in ('reg query "%~1" /v InstallPath 2^>nul') do set "GITROOT=%%B"
if defined GITROOT if exist "%GITROOT%\bin\bash.exe" set "BASH=%GITROOT%\bin\bash.exe"
set "GITROOT="
goto :eof

:bash_from_git_on_path
REM git.exe on PATH -> its sibling ..\bin\bash.exe.
for %%I in (git.exe) do set "GITEXE=%%~$PATH:I"
if not defined GITEXE goto :eof
for %%I in ("%GITEXE%") do set "GITDIR=%%~dpI.."
if exist "%GITDIR%\bin\bash.exe" set "BASH=%GITDIR%\bin\bash.exe"
set "GITEXE="
set "GITDIR="
goto :eof
