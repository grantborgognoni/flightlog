// Text for an error a command or a promise rejected with.

/** The message of an error: a command's `CommandError`, an `Error`, or anything else as a string. */
export function errorText(e: unknown): string {
  if (typeof e === 'object' && e !== null && 'message' in e && typeof e.message === 'string') return e.message;
  return String(e);
}

/** True for the error a command gives for a session the index no longer has, such as a deleted one. */
export function isMissingSession(e: unknown): boolean {
  // Matches the message of the core's `Error::SessionNotFound`.
  return errorText(e).startsWith('no session with id ');
}
