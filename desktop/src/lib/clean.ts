import { toMessage } from './errors';

/**
 * Clean the items one after another. An item that fails does not stop the rest.
 * `clean` throws or returns the reasons when it fails; all of them are returned.
 */
export async function cleanEach<T>(
  items: Iterable<T>,
  clean: (item: T) => Promise<string[] | void>,
  onCleaned?: (item: T) => void
): Promise<string[]> {
  const errors: string[] = [];
  for (const item of items) {
    try {
      const reasons = (await clean(item)) ?? [];
      errors.push(...reasons);
      if (reasons.length === 0) onCleaned?.(item);
    } catch (err) {
      errors.push(toMessage(err));
    }
  }
  return errors;
}

const SHOWN_ERRORS = 5;

/** The errors as text for the page, or null when there are none. */
export function errorText(errors: string[]): string | null {
  if (errors.length === 0) return null;
  const hidden = errors.length - SHOWN_ERRORS;
  const lines = errors.slice(0, SHOWN_ERRORS);
  if (hidden > 0) lines.push(`...and ${hidden} more`);
  return ['Some items could not be cleaned:', ...lines].join('\n');
}
