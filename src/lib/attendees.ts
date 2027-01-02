/**
 * Stored attendee strings are `Name <email>` when the calendar source
 * provided both (DESIGN.md §11 Q4), bare emails, or bare names.
 * Displays use the name part only; the email part feeds the
 * email-summary compose step.
 */

const BARE_EMAIL = /^[^\s@<>]+@[^\s@<>]+$/;

export function attendeeDisplayName(value: string): string {
  const match = value.match(/^(.*?)\s*<[^<>]*>$/);
  const name = match?.[1]?.trim();
  return name ? name : value.trim();
}

export function attendeeEmailAddress(value: string): string | null {
  const bracketed = value.match(/<([^<>]+)>/);
  if (bracketed) {
    const email = bracketed[1].trim();
    return BARE_EMAIL.test(email) ? email : null;
  }
  const trimmed = value.trim();
  return BARE_EMAIL.test(trimmed) ? trimmed : null;
}

export function isPlausibleEmailAddress(value: string): boolean {
  return BARE_EMAIL.test(value.trim());
}
