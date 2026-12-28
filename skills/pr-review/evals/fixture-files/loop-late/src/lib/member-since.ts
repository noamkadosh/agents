/** "Member since" label for a join date stored as YYYY-MM-DD. */
export function memberSince(joinedOn: string): string {
  const date = new Date(joinedOn);
  return `Member since ${date.getDate()}/${date.getMonth() + 1}/${date.getFullYear()}`;
}
