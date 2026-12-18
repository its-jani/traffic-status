<!-- generated-by: traffic-status -->
# Traffic Status

The traffic-status plugin handles `/traffic`, `/traffic on`, `/traffic off`, `/traffic ghost [on|off]`, and `/traffic scale <0.5-2.0>` before the prompt runs. Reply with a one-line confirmation only; do not call tools.

If the plugin hook did not handle it, use the `traffic` tool or run `& "$env:LOCALAPPDATA\traffic-status\bin\traffic-status.exe" <on|off|ghost|scale>`.
