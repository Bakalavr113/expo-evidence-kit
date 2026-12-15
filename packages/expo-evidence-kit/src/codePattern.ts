/** Literal ASCII prefix and a nonempty ASCII body. */
export type CodePattern = Readonly<{
  prefix: string;
  body: 'digits' | 'alphanumeric' | 'alnum';
}>;

export const defaultCodePattern: CodePattern = Object.freeze({ prefix: 'INV-', body: 'digits' });

// Used by the example and independent SQLite comparison. Native writes and
// lookup always validate against the pattern stored in the workspace.
export function matchesCode(pattern: CodePattern, code: string): boolean {
  if (!pattern.prefix || !code.startsWith(pattern.prefix)) return false;
  const body = code.slice(pattern.prefix.length);
  return pattern.body === 'digits' ? /^[0-9]+$/.test(body) : /^[A-Za-z0-9]+$/.test(body);
}
