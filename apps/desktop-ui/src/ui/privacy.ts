/** Keep local diagnostics useful without displaying or logging user paths,
 * query URLs, or labelled secrets. Credentials use generic errors regardless
 * of backend message, as an unlabeled key cannot be recognized reliably. */
export function privateErrorText(value: unknown, maxLength = 300): string {
  const text = typeof value === "string" ? value : value instanceof Error ? value.message : "Unexpected error";
  return text
    .replace(/\b(?:https?|file):\/\/[^\s<>"']+/gi, "[redacted URL]")
    .replace(/\b(Bearer|Basic)\s+[^\s,;\"']+/gi, "$1 [redacted]")
    .replace(/\bdata:[^,\s]+,[^\s<>"']+/gi, "[redacted embedded data]")
    .replace(/(\b(?:api[-_ ]?key|app[-_ ]?token|access[-_ ]?token|refresh[-_ ]?token|authorization|credential|password|secret|token)\b["']?\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[^\s&,;]+)/gi, "$1[redacted]")
    .replace(/\b[A-Za-z]:[\\/][^\r\n<>"|]*/g, "[redacted path]")
    .replace(/\\\\[^\r\n<>"|]+/g, "[redacted path]")
    .replace(/(^|[\s(=])\/(?:Users|home|tmp|var|mnt|workspace|private|Volumes|root|opt|etc|media|run|data)\/[^\r\n<>"|]*/gi, "$1[redacted path]")
    .replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/g, "")
    .trim()
    .slice(0, maxLength) || "Unexpected error";
}

export function privateDiagnosticText(value: unknown): string {
  const text = typeof value === "string" ? value : "Diagnostic unavailable";
  // Redact listening history even if an older native host supplies it. Keep
  // the event and result useful for troubleshooting, not its private title.
  if (/^Detected track:/i.test(text)) return "Windows media track detected";
  if (/^Lookup finished for /i.test(text)) {
    const status = text.match(/status:\s*(found|not_found|instrumental|error|idle|loading)\b/i)?.[1];
    return status ? `Lyrics lookup finished · ${status}` : "Lyrics lookup finished";
  }
  return privateErrorText(text, 1000);
}

export function privateActionError(action: string, error: unknown): string {
  return /credential/i.test(action)
    ? action + " failed. Check Windows Credential Manager and try again."
    : action + " failed: " + privateErrorText(error);
}
