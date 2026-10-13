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
REM  NOTE: this file is intentionally ASCII-only. cmd.exe parses batch
REM  files with the system ANSI code page (GBK on zh-CN Windows), so
REM  UTF-8 Chinese text here would be garbled.
REM ============================================================
setlocal

REM ---- locate Git Bash -------------------------------------------------
set "BASH="
if exist "%ProgramFiles%\Git\bin\bash.exe" set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not defined BASH if exist "%ProgramFiles(x86)%\Git\bin\bash.exe" set "BASH=%ProgramFiles(x86)%\Git\bin\bash.exe"
if not defined BASH if exist "%LOCALAPPDATA%\Programs\Git\bin\bash.exe" set "BASH=%LOCALAPPDATA%\Programs\Git\bin\bash.exe"
if not defined BASH for %%I in (bash.exe) do set "BASH=%%~$PATH:I"

if not defined BASH (
    echo [ERROR] Git Bash not found.
    echo         Install "Git for Windows" from https://git-scm.com and retry.
    echo.
    echo         release.sh is a POSIX bash script and cannot run under cmd.exe
    echo         directly; it needs bash to interpret it.
    exit /b 1
)

REM ---- delegate -------------------------------------------------------
REM Convert D:\a\b\  ->  D:/a/b/  (bash accepts drive-letter paths with
REM forward slashes; backslashes would be read as escapes).
set "HERE=%~dp0"
set "HERE=%HERE:\=/%"

REM -l (login shell) so PATH includes node / npm from the user profile.
"%BASH%" -lc "cd '%HERE%' && ./release.sh %*"
exit /b %ERRORLEVEL%
