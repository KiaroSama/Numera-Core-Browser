# CLI exit codes

| Code | Meaning |
| ---: | --- |
| `0` | The command completed successfully or Core accepted the operation. |
| `2` | Invalid input, such as invalid arguments or configuration. |
| `3` | A required dependency or capability is unavailable. |
| `4` | Authentication or authorization failed. |
| `5` | A runtime or update failure was verified. |
| `6` | Cancellation was confirmed. |
| `7` | The outcome requires reconciliation. |

Acceptance does not mean the operation finished. An accepted operation's JSON includes its `operation_id` and current `state`. A cancellation request acknowledges intent; only a terminal `cancelled` observation confirms cancellation. Reconcile an unknown outcome before retrying. A successful `doctor` command reports that diagnostics ran, even if neither engine is installed.

## Output and redaction

With `--json`, stdout contains only the machine-readable UTF-8 JSON result or sanitized error. Keep banners, progress text, diagnostics, and logs off stdout. IPC stdout is reserved for framed protocol messages. Send diagnostic text to stderr and the run log.

Use stable error codes and sanitized messages and details. Redact before writing to any sink, including JSON, stderr, log files, and captured browser stderr. Never print credentials, bearer tokens, proxy credentials or credentialed URLs, cookies, authorization headers, or private diagnostic payloads. The same rules apply at `DEBUG` level.

## Per-run log file

Create a new UTF-8 log at launcher/project-relative `logs/numera-core_YYYY-MM-DD_HH-mm-ss_UTC.log`, independent of the current working directory. Use UTC for both filename and record timestamps. Never overwrite a prior run; append `_1`, `_2`, and so on before `.log` when names collide. If Core cannot initialize the file, report the failure on stderr and continue logging there. Do not claim that a file was created.

Records use `[YYYY-MM-DD HH:mm:ss UTC] [LEVEL] [COMPONENT] Message` with sanitized `key=value` fields when needed. The CLI logs `DEBUG`, `INFO`, `WARNING`, and `ERROR` records and flushes and closes the file at exit.
