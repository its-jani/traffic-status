<!-- generated-by: traffic-status -->
# /traffic

Run immediately; never ask for confirmation or wait for the process.

- `/traffic` or `/traffic on` — detached launch:
  ```powershell
  Start-Process -WindowStyle Hidden "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" -ArgumentList 'on','Gemini'
  ```
- `/traffic off` — non-blocking shutoff:
  ```powershell
  Start-Process -WindowStyle Hidden "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" -ArgumentList 'off'
  ```
- `/traffic ghost on|off` or `/traffic scale <0.5-2.0>` — pass the arguments through the same detached command.
