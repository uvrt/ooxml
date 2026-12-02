- `HostedSession.open` raises the host's `ToolError` when the format refuses the document as not
  supported yet (a workbook while declared tables or a write policy apply), with its
  `details.not_supported`, in place of an `ArgumentError`.
