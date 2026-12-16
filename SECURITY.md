# Security Policy

## Offline Architecture

ExtWheel is designed to operate **100% offline**:

- No outbound network requests, analytics, crash reporting, or auto-updater checks.
- WebView2 windows enforce a strict Content Security Policy (`default-src 'self'`, local Tauri IPC only).
- Word document conversion via Microsoft Word COM forces macros disabled (`AutomationSecurity = 3`) and opens source files read-only.
- Explorer reveal commands validate existence and canonicalize target paths before invoking `explorer.exe`.

## Supported Versions

| Version | Supported |
| ------- | --------- |
| 0.1.x   | Yes       |

## Reporting a Vulnerability

Please report security issues privately through GitHub Security Advisories for this repository rather than opening a public issue.
