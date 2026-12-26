const PREFIX = "confirmation_required:";

/**
 * Run an action the backend may refuse until the user confirms it.
 * Resolves to false when the user declines; other errors are passed on.
 */
export async function withConfirmation(
  run: (confirmed: boolean) => Promise<unknown>,
  ask: (detail: string) => boolean,
): Promise<boolean> {
  try {
    await run(false);
    return true;
  } catch (e) {
    const message = String(e);
    if (!message.startsWith(PREFIX)) throw e;
    if (!ask(message.slice(PREFIX.length))) return false;
  }
  await run(true);
  return true;
}
